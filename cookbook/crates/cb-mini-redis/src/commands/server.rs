//! Server commands: PING, ECHO, QUIT, COMMAND, INFO, and DEBUG (the hooks the checks use to run an expiry cycle
//! or a sweep on demand).

use crate::commands::TABLE;
use crate::engine::{Engine, Out, R, fr, int, up};
use crate::protocol::{B, Frame};

impl Engine {
    pub(crate) fn c_ping(&mut self, c: u64, a: &[B]) -> R {
        if a.len() > 2 {
            return Err(Frame::err(
                "ERR wrong number of arguments for 'ping' command",
            ));
        }
        if self.sub_count(c) > 0 {
            return fr(Frame::bulks([
                b"pong".to_vec(),
                a.get(1).cloned().unwrap_or_default(),
            ]));
        }
        fr(match a.get(1) {
            Some(m) => Frame::bulk(m),
            None => Frame::Simple("PONG".into()),
        })
    }
    pub(crate) fn c_echo(&mut self, _: u64, a: &[B]) -> R {
        fr(Frame::bulk(&a[1]))
    }
    pub(crate) fn c_quit(&mut self, _: u64, _: &[B]) -> R {
        Ok(Out::Quit)
    }
    pub(crate) fn c_command(&mut self, _: u64, a: &[B]) -> R {
        match a.get(1).map(|x| up(x)).as_deref() {
            None => fr(Frame::bulks(
                TABLE.iter().map(|c| c.name.to_lowercase().into_bytes()),
            )),
            Some("COUNT") => int(TABLE.len() as i64),
            _ => Err(Frame::err("ERR unknown subcommand for COMMAND")),
        }
    }

    pub(crate) fn c_info(&mut self, _: u64, _: &[B]) -> R {
        let s = &self.stats;
        let (aof_on, aof_size) = self.aof.as_ref().map_or((0, 0), |a| (1, a.size));
        let text = format!(
            "# Server\r\nredis_version:0.1.0-mini\r\nuptime_in_seconds:{}\r\n\
             # Clients\r\nconnected_clients:{}\r\nblocked_clients:{}\r\ntotal_connections_received:{}\r\n\
             # Stats\r\ntotal_commands_processed:{}\r\nexpired_keys:{}\r\nslow_subscriber_disconnects:{}\r\n\
             # Persistence\r\naof_enabled:{aof_on}\r\naof_current_size:{aof_size}\r\naof_fsyncs:{}\r\naof_rewrites:{}\r\n\
             aof_rewrite_in_progress:{}\r\naof_truncated_bytes:{}\r\nrdb_saves:{}\r\nrdb_bgsave_in_progress:{}\r\n\
             rdb_changes_since_last_save:{}\r\n# Keyspace\r\ndb0:keys={},expires={}\r\n",
            self.started.elapsed().as_secs(),
            self.clients.len(),
            self.blocked.len(),
            s.connections,
            s.commands,
            s.expired,
            s.slow_kills,
            s.fsyncs,
            s.rewrites,
            self.bg_rewrite as u8,
            s.aof_truncated,
            s.saves,
            self.bg_save as u8,
            self.dirty - self.saved_at_dirty,
            self.map.len(),
            self.expires.len(),
        );
        fr(Frame::bulk(text))
    }

    /// DEBUG SWEEP: delete every expired key now. DEBUG EXPIRE-CYCLE: one uncapped sampling cycle (tests use these
    /// to run the active-expiry algorithm deterministically instead of racing a timer).
    pub(crate) fn c_debug(&mut self, _: u64, a: &[B]) -> R {
        match up(&a[1]).as_str() {
            "SWEEP" => {
                let dead: Vec<B> = self
                    .expires
                    .items
                    .iter()
                    .filter(|(_, t)| *t <= self.now)
                    .map(|(k, _)| k.clone())
                    .collect();
                dead.iter().for_each(|k| self.delete_expired(k));
                int(dead.len() as i64)
            }
            "EXPIRE-CYCLE" => {
                let n = self.active_expire_cycle(10_000, None);
                int(n as i64)
            }
            _ => Err(Frame::err("ERR unknown DEBUG subcommand")),
        }
    }
}
