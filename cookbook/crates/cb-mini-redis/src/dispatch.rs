//! Stage 8, the executor loop. Look a command up in the table, check its arity, gate it by connection state
//! (subscriber mode, MULTI queueing), run it, and log it. A pipelined batch can pause at BLPOP and resume
//! later, so its replies stay in order. `run` is the thread: drain the channel, execute, write the log, and
//! only then send the replies (group commit).

use std::collections::HashMap;
use std::sync::OnceLock;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

use crossbeam_channel as xc;

use crate::commands::TABLE;
use crate::config::IoOp;
use crate::engine::{
    Batch, BatchReply, BlockSpec, Blocked, ClientState, Cmd, Engine, Msg, Out, up,
};
use crate::protocol::{B, Frame};

impl Engine {
    fn lookup(name: &str) -> Option<&'static Cmd> {
        static IDX: OnceLock<HashMap<&'static str, &'static Cmd>> = OnceLock::new();
        IDX.get_or_init(|| TABLE.iter().map(|c| (c.name, c)).collect())
            .get(name)
            .copied()
    }

    fn validate(args: &[B]) -> Result<&'static Cmd, Frame> {
        let name = up(&args[0]);
        let Some(cmd) = Engine::lookup(&name) else {
            return Err(Frame::err(format!(
                "ERR unknown command '{}'",
                String::from_utf8_lossy(&args[0])
            )));
        };
        let n = args.len() as i32;
        if (cmd.arity > 0 && n != cmd.arity) || (cmd.arity < 0 && n < -cmd.arity) {
            return Err(Frame::err(format!(
                "ERR wrong number of arguments for '{}' command",
                name.to_lowercase()
            )));
        }
        Ok(cmd)
    }

    pub(crate) fn client(&mut self, id: u64) -> &mut ClientState {
        self.clients.entry(id).or_default()
    }

    /// Connection-state gating (subscriber mode, MULTI queueing) then real execution.
    pub(crate) fn dispatch(&mut self, conn: u64, args: &[B]) -> Out {
        let name = up(&args[0]);
        let c = self.client(conn);
        if c.subs.len() + c.psubs.len() > 0
            && !matches!(
                name.as_str(),
                "SUBSCRIBE" | "UNSUBSCRIBE" | "PSUBSCRIBE" | "PUNSUBSCRIBE" | "PING" | "QUIT"
            )
        {
            return Out::R(Frame::err(format!(
                "ERR Can't execute '{}': only (P)SUBSCRIBE / (P)UNSUBSCRIBE / PING / QUIT are allowed in this context",
                name.to_lowercase()
            )));
        }
        if c.multi.is_some()
            && !matches!(
                name.as_str(),
                "EXEC" | "DISCARD" | "MULTI" | "WATCH" | "QUIT"
            )
        {
            // a snapshot taken in the middle of a transaction would hold half of it
            let checked = if matches!(name.as_str(), "SAVE" | "BGSAVE") {
                Err(Frame::err("ERR Command not allowed inside a transaction"))
            } else {
                Engine::validate(args)
            };
            return Out::R(match checked {
                Ok(_) => {
                    self.client(conn)
                        .multi
                        .as_mut()
                        .unwrap()
                        .push(args.to_vec());
                    Frame::Simple("QUEUED".into())
                }
                Err(e) => {
                    self.client(conn).multi_err = true; // EXEC will refuse to run a transaction with a bad command
                    e
                }
            });
        }
        self.execute(conn, args)
    }

    pub(crate) fn execute(&mut self, conn: u64, args: &[B]) -> Out {
        self.now = self.clock.now_ms();
        self.stats.commands += 1;
        let cmd = match Engine::validate(args) {
            Ok(c) => c,
            Err(e) => return Out::R(e),
        };
        // expiry also bumps `dirty`, but logs its own DEL: it must not get a failed command logged
        let before = self.dirty - self.stats.expired;
        self.custom = false;
        let out = match (cmd.f)(self, conn, args) {
            Ok(o) => o,
            Err(e) => Out::R(e),
        };
        if cmd.write && self.dirty - self.stats.expired != before && !self.custom {
            self.log.push(args.to_vec()); // default: replicate the command as received
        }
        out
    }

    fn run_batch(&mut self, mut st: Batch) {
        while let Some(cmd) = st.cmds.pop_front() {
            match self.dispatch(st.conn, &cmd) {
                Out::R(f) => st.frames.push(f),
                Out::Multi(v) => st.frames.extend(v),
                Out::Quit => {
                    st.frames.push(Frame::ok());
                    st.close = true;
                    break;
                }
                Out::Block(spec) => {
                    self.block(st, spec);
                    return;
                }
            }
        }
        if let Some(tx) = st.tx {
            self.outbox.push((
                tx,
                BatchReply {
                    frames: st.frames,
                    close: st.close,
                },
            ));
        }
    }

    fn block(&mut self, st: Batch, spec: BlockSpec) {
        // a huge timeout saturates the cast to u64, so the addition must saturate too
        let deadline = (spec.timeout_ms > 0).then(|| self.now.saturating_add(spec.timeout_ms));
        for k in &spec.keys {
            self.waiters
                .entry(k.clone())
                .or_default()
                .push_back(st.conn);
        }
        self.blocked.insert(
            st.conn,
            Blocked {
                keys: spec.keys,
                left: spec.left,
                deadline,
                st,
            },
        );
    }

    fn unblock(&mut self, conn: u64) -> Option<Blocked> {
        let b = self.blocked.remove(&conn)?;
        for k in &b.keys {
            if let Some(q) = self.waiters.get_mut(k) {
                q.retain(|c| *c != conn);
                if q.is_empty() {
                    self.waiters.remove(k);
                }
            }
        }
        Some(b)
    }

    /// A list got new elements: hand them to the longest-waiting blocked clients, FIFO, and resume their batches.
    fn serve_waiters(&mut self, key: &[u8]) {
        while let Some(&conn) = self.waiters.get(key).and_then(|q| q.front()) {
            let left = self.blocked[&conn].left;
            let popped = match self.get_list(key, false) {
                Ok(Some(l)) => {
                    if left {
                        l.pop_front()
                    } else {
                        l.pop_back()
                    }
                }
                _ => None,
            };
            let Some(v) = popped else { break };
            self.after_write(key);
            let name: &[u8] = if left { b"LPOP" } else { b"RPOP" };
            self.log.push(vec![name.to_vec(), key.to_vec()]); // a served BLPOP is persisted as the plain pop it was
            let mut b = self.unblock(conn).expect("waiter is blocked");
            b.st.frames.push(Frame::bulks([key.to_vec(), v]));
            self.run_batch(b.st);
        }
    }

    fn settle(&mut self) {
        while let Some(k) = self.ready.pop_front() {
            self.serve_waiters(&k);
        }
    }

    fn drop_client(&mut self, id: u64) {
        self.unblock(id);
        self.unwatch(id);
        self.unsubscribe_all(id);
        self.clients.remove(&id);
    }

    pub(crate) fn handle(&mut self, m: Msg) {
        match m {
            Msg::Connect { id, push, kill } => {
                self.stats.connections += 1;
                let c = self.client(id);
                c.push = Some(push);
                c.kill = Some(kill);
            }
            Msg::Req { conn, cmds, reply } => {
                let st = Batch {
                    conn,
                    cmds: cmds.into(),
                    frames: vec![],
                    close: false,
                    tx: Some(reply),
                };
                self.run_batch(st);
            }
            Msg::Disconnect(id) => self.drop_client(id),
            Msg::BgDone(kind, res) => self.bg_done(kind, res),
            Msg::Shutdown(ack) => self.shutdown = Some(ack),
        }
        self.settle();
    }

    pub(crate) fn on_tick(&mut self) {
        self.now = self.clock.now_ms();
        let mut due: Vec<(u64, u64)> = self
            .blocked
            .iter()
            .filter_map(|(c, b)| b.deadline.filter(|d| *d <= self.now).map(|d| (d, *c)))
            .collect();
        due.sort(); // earliest deadline first
        for (_, c) in due {
            if let Some(mut b) = self.unblock(c) {
                b.st.frames.push(Frame::NullArray); // BLPOP timeout reply
                self.run_batch(b.st);
            }
        }
        self.tick_n = self.tick_n.wrapping_add(1);
        if let Some(n) = self.cfg.active_expire_every
            && self.tick_n.is_multiple_of(n)
        {
            self.active_expire_cycle(64, Some(Duration::from_millis(2)));
        }
        self.everysec_sync();
        self.settle();
    }

    /// The executor thread: block on the channel, drain everything queued (so one fsync covers many clients: group
    /// commit), execute, persist, THEN release the replies. Real Redis does the same in `beforeSleep`.
    pub(crate) fn run(mut self, rx: xc::Receiver<Msg>) {
        let mut last_tick = Instant::now();
        loop {
            match rx.recv_timeout(Duration::from_millis(10)) {
                Ok(m) => {
                    self.handle(m);
                    for _ in 0..1024 {
                        match rx.try_recv() {
                            Ok(m) => self.handle(m),
                            Err(_) => break,
                        }
                    }
                }
                Err(xc::RecvTimeoutError::Timeout) => {}
                Err(xc::RecvTimeoutError::Disconnected) => break,
            }
            if last_tick.elapsed() >= Duration::from_millis(10) {
                last_tick = Instant::now();
                self.on_tick();
            }
            if !self.commit() {
                break; // like Redis under fsync=always: stop rather than acknowledge writes that may be lost
            }
            if self.shutdown.is_some() {
                break;
            }
        }
        // an `everysec` fsync still in flight may yet fail: wait for it before reporting anything
        self.join_syncer();
        let synced = self
            .aof
            .as_ref()
            .is_none_or(|a| self.cfg.io.sync_all(IoOp::FinalSync, &a.file).is_ok());
        // dropping the ack without sending makes `Server::shutdown` report the failure
        if synced
            && !self.aof_failed.load(SeqCst)
            && let Some(ack) = self.shutdown.take()
        {
            let _ = ack.send(());
        }
    }
}
