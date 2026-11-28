//! Stage 6, what the executor owns. The five value types, the per-connection state, the messages the connection
//! tasks send, and the [`Engine`] itself: one struct that holds every key, every watcher, every subscriber and
//! every blocked client. Only the executor thread touches it, so none of it needs a lock.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs::File;
use std::io;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use crossbeam_channel as xc;
use tokio::sync::{Notify, mpsc, oneshot};

use crate::clock::{Clock, Rng};
use crate::config::{Config, Fsync};
use crate::protocol::{B, Frame, parse_dec};
use crate::zset::ZSet;

#[derive(Clone)]
pub(crate) enum Value {
    Str(B),
    List(VecDeque<B>),
    Hash(BTreeMap<B, B>), // BTree* instead of hash tables: deterministic reply order (real Redis: unspecified)
    Set(BTreeSet<B>),
    ZSet(ZSet),
}

impl Value {
    pub(crate) fn type_name(&self) -> &'static str {
        match self {
            Value::Str(_) => "string",
            Value::List(_) => "list",
            Value::Hash(_) => "hash",
            Value::Set(_) => "set",
            Value::ZSet(_) => "zset",
        }
    }
    /// Redis never stores an empty aggregate: the key disappears with its last element.
    pub(crate) fn is_empty(&self) -> bool {
        match self {
            Value::Str(_) => false,
            Value::List(l) => l.is_empty(),
            Value::Hash(h) => h.is_empty(),
            Value::Set(s) => s.is_empty(),
            Value::ZSet(z) => z.len() == 0,
        }
    }
}

/// Keys with a TTL in a Vec (O(1) uniform random sampling for the active-expiry cycle) plus a position index.
#[derive(Clone, Default)]
pub(crate) struct Expires {
    pub(crate) items: Vec<(B, u64)>,
    pos: HashMap<B, usize>,
}

impl Expires {
    pub(crate) fn len(&self) -> usize {
        self.items.len()
    }
    pub(crate) fn get(&self, key: &[u8]) -> Option<u64> {
        self.pos.get(key).map(|&i| self.items[i].1)
    }
    pub(crate) fn set(&mut self, key: &[u8], at: u64) {
        match self.pos.get(key) {
            Some(&i) => self.items[i].1 = at,
            None => {
                self.pos.insert(key.to_vec(), self.items.len());
                self.items.push((key.to_vec(), at));
            }
        }
    }
    pub(crate) fn remove(&mut self, key: &[u8]) -> bool {
        let Some(i) = self.pos.remove(key) else {
            return false;
        };
        self.items.swap_remove(i);
        if i < self.items.len() {
            self.pos.insert(self.items[i].0.clone(), i);
        }
        true
    }
    pub(crate) fn clear(&mut self) {
        self.items.clear();
        self.pos.clear();
    }
}

#[derive(Default, Clone, Debug)]
pub(crate) struct Stats {
    pub(crate) commands: u64,
    pub(crate) connections: u64,
    pub(crate) expired: u64,
    pub(crate) slow_kills: u64,
    pub(crate) fsyncs: u64,
    pub(crate) rewrites: u64,
    pub(crate) saves: u64,
    pub(crate) aof_truncated: u64,
}

#[derive(Default)]
pub(crate) struct ClientState {
    pub(crate) push: Option<mpsc::Sender<Frame>>, // bounded queue of pub/sub pushes to this connection's writer
    pub(crate) kill: Option<Arc<Notify>>,         // wakes the connection task to close the socket
    pub(crate) subs: BTreeSet<B>,
    pub(crate) psubs: BTreeSet<B>,
    pub(crate) multi: Option<Vec<Vec<B>>>,
    pub(crate) multi_err: bool,
    pub(crate) watched: Vec<B>,
}

pub(crate) struct BatchReply {
    pub(crate) frames: Vec<Frame>,
    pub(crate) close: bool,
}

/// One pipelined batch from one connection. It can PAUSE in the middle (BLPOP) and be resumed later with the
/// commands after the blocking one still queued, which keeps replies in order.
pub(crate) struct Batch {
    pub(crate) conn: u64,
    pub(crate) cmds: VecDeque<Vec<B>>,
    pub(crate) frames: Vec<Frame>,
    pub(crate) close: bool,
    pub(crate) tx: Option<oneshot::Sender<BatchReply>>,
}

pub(crate) struct BlockSpec {
    pub(crate) keys: Vec<B>,
    pub(crate) left: bool,
    pub(crate) timeout_ms: u64,
}

pub(crate) struct Blocked {
    pub(crate) keys: Vec<B>,
    pub(crate) left: bool,
    pub(crate) deadline: Option<u64>,
    pub(crate) st: Batch,
}

pub(crate) enum Out {
    R(Frame),
    Multi(Vec<Frame>),
    Block(BlockSpec),
    Quit,
}

pub(crate) enum Bg {
    Save,
    Rewrite,
}

pub(crate) enum Msg {
    Connect {
        id: u64,
        push: mpsc::Sender<Frame>,
        kill: Arc<Notify>,
    },
    Req {
        conn: u64,
        cmds: Vec<Vec<B>>,
        reply: oneshot::Sender<BatchReply>,
    },
    Disconnect(u64),
    BgDone(Bg, Result<(), String>),
    Shutdown(oneshot::Sender<()>),
}

pub(crate) type R = Result<Out, Frame>;
type Handler = fn(&mut Engine, u64, &[B]) -> R;

pub(crate) struct Cmd {
    pub(crate) name: &'static str,
    pub(crate) arity: i32, // Redis convention: n > 0 exact argc (name included), n < 0 at least -n
    pub(crate) write: bool,
    pub(crate) f: Handler,
}

pub(crate) struct Aof {
    pub(crate) file: File,
    pub(crate) policy: Fsync,
    pub(crate) size: u64,
    pub(crate) unsynced: bool,
    pub(crate) last_sync: Instant,
    pub(crate) syncer: Option<std::thread::JoinHandle<()>>, // the `everysec` fsync in flight
}

pub(crate) struct Engine {
    pub(crate) map: BTreeMap<B, Value>, // BTreeMap: sorted KEYS and a SCAN cursor that is just "the last key I returned"
    pub(crate) expires: Expires,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) now: u64,
    pub(crate) dirty: u64,
    pub(crate) custom: bool, // a handler already pushed its own (rewritten) AOF record
    pub(crate) loading: bool, // replaying the AOF/RDB: expiry is suspended, like Redis
    pub(crate) in_exec: bool,
    pub(crate) log: Vec<Vec<B>>, // records to append to the AOF at the end of this loop iteration
    pub(crate) aof: Option<Aof>,
    pub(crate) rewrite_buf: Option<Vec<u8>>, // while a background rewrite runs, writes accumulate here and are appended at the end
    pub(crate) clients: HashMap<u64, ClientState>,
    pub(crate) watchers: HashMap<B, BTreeSet<u64>>,
    pub(crate) dirty_clients: BTreeSet<u64>,
    pub(crate) channels: HashMap<B, BTreeSet<u64>>,
    pub(crate) patterns: HashMap<B, BTreeSet<u64>>,
    pub(crate) waiters: HashMap<B, VecDeque<u64>>, // per list key, FIFO queue of blocked clients
    pub(crate) blocked: HashMap<u64, Blocked>,
    pub(crate) ready: VecDeque<B>, // keys with waiters that got data, oldest first
    pub(crate) outbox: Vec<(oneshot::Sender<BatchReply>, BatchReply)>,
    pub(crate) stats: Stats,
    pub(crate) rng: Rng,
    pub(crate) cfg: Config,
    pub(crate) tx: xc::Sender<Msg>,
    pub(crate) bg_save: bool,
    pub(crate) bg_rewrite: bool,
    pub(crate) rewrite_scheduled: bool, // BGREWRITEAOF inside MULTI: starts when EXEC has finished
    pub(crate) aof_failed: Arc<AtomicBool>, // a write or sync of the log failed: nothing more may be acknowledged
    pub(crate) saved_at_dirty: u64,
    pub(crate) bg_save_dirty: u64, // becomes saved_at_dirty only if the background save succeeds
    pub(crate) tick_n: u32,
    pub(crate) started: Instant,
    pub(crate) shutdown: Option<oneshot::Sender<()>>,
}

const SYNTAX: &str = "ERR syntax error";
pub(crate) const NOT_INT: &str = "ERR value is not an integer or out of range";
const NOT_FLOAT: &str = "ERR value is not a valid float";
pub(crate) const WRONGTYPE: &str =
    "WRONGTYPE Operation against a key holding the wrong kind of value";

fn wrongtype() -> Frame {
    Frame::err(WRONGTYPE)
}
pub(crate) fn syntax() -> Frame {
    Frame::err(SYNTAX)
}
pub(crate) fn fr(f: Frame) -> R {
    Ok(Out::R(f))
}
pub(crate) fn int(n: i64) -> R {
    fr(Frame::Int(n))
}
pub(crate) fn pi64(a: &[u8]) -> Result<i64, Frame> {
    parse_dec(a).ok_or_else(|| Frame::err(NOT_INT))
}
pub(crate) fn pf64(a: &[u8]) -> Result<f64, Frame> {
    let s = std::str::from_utf8(a).map_err(|_| Frame::err(NOT_FLOAT))?;
    match s.to_ascii_lowercase().as_str() {
        "inf" | "+inf" => Ok(f64::INFINITY),
        "-inf" => Ok(f64::NEG_INFINITY),
        t => t
            .parse::<f64>()
            .ok()
            .filter(|x| !x.is_nan() && !t.contains("nan"))
            .ok_or_else(|| Frame::err(NOT_FLOAT)),
    }
}
pub(crate) fn up(a: &[u8]) -> String {
    String::from_utf8_lossy(a).to_ascii_uppercase()
}
/// Redis range semantics: negative indexes count from the end, out-of-range ends are clamped.
pub(crate) fn norm_range(start: i64, stop: i64, len: usize) -> Option<(usize, usize)> {
    let n = len as i64;
    let s = if start < 0 { (n + start).max(0) } else { start };
    let e = if stop < 0 { n + stop } else { stop.min(n - 1) };
    (s <= e && s < n).then_some((s as usize, e as usize))
}
pub(crate) fn pbound(a: &[u8]) -> Result<(f64, bool), Frame> {
    let (excl, body) = match a.first() {
        Some(b'(') => (true, &a[1..]),
        _ => (false, a),
    };
    pf64(body)
        .map(|v| (v, excl))
        .map_err(|_| Frame::err("ERR min or max is not a float"))
}

macro_rules! typed {
    ($name:ident, $var:ident, $t:ty, $new:expr) => {
        /// typed accessor: WRONGTYPE on mismatch; `create` inserts an empty value of the right type
        pub(crate) fn $name(&mut self, key: &[u8], create: bool) -> Result<Option<&mut $t>, Frame> {
            self.expire_if_needed(key);
            if create && !self.map.contains_key(key) {
                self.map.insert(key.to_vec(), Value::$var($new));
            }
            match self.map.get_mut(key) {
                None => Ok(None),
                Some(Value::$var(x)) => Ok(Some(x)),
                Some(_) => Err(wrongtype()),
            }
        }
    };
}

impl Engine {
    typed!(get_str, Str, B, Vec::new());
    typed!(get_list, List, VecDeque<B>, VecDeque::new());
    typed!(get_hash, Hash, BTreeMap<B, B>, BTreeMap::new());
    typed!(get_set, Set, BTreeSet<B>, BTreeSet::new());
    typed!(get_zset, ZSet, ZSet, ZSet::default());

    pub(crate) fn new(
        cfg: Config,
        clock: Arc<dyn Clock>,
        tx: xc::Sender<Msg>,
    ) -> io::Result<Engine> {
        let mut e = Engine {
            map: BTreeMap::new(),
            expires: Expires::default(),
            now: clock.now_ms(),
            clock,
            dirty: 0,
            custom: false,
            loading: false,
            in_exec: false,
            log: vec![],
            aof: None,
            rewrite_buf: None,
            clients: HashMap::new(),
            watchers: HashMap::new(),
            dirty_clients: BTreeSet::new(),
            channels: HashMap::new(),
            patterns: HashMap::new(),
            waiters: HashMap::new(),
            blocked: HashMap::new(),
            ready: VecDeque::new(),
            outbox: vec![],
            stats: Stats::default(),
            rng: Rng(0x2545_F491_4F6C_DD1D),
            cfg: cfg.clone(),
            tx,
            bg_save: false,
            bg_rewrite: false,
            rewrite_scheduled: false,
            aof_failed: Arc::new(AtomicBool::new(false)),
            saved_at_dirty: 0,
            bg_save_dirty: 0,
            tick_n: 0,
            started: Instant::now(),
            shutdown: None,
        };
        e.load_persistence()?;
        Ok(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_range_indexes_count_from_the_end() {
        assert_eq!(norm_range(-2, -1, 5), Some((3, 4)));
        assert_eq!(norm_range(0, 100, 3), Some((0, 2)), "a far end is clamped");
        assert_eq!(norm_range(3, 1, 5), None, "start after stop");
        assert_eq!(norm_range(5, 6, 5), None, "start past the end");
    }

    #[test]
    fn the_ttl_index_stays_right_after_a_swap_remove() {
        let mut e = Expires::default();
        e.set(b"a", 10);
        e.set(b"b", 20);
        e.set(b"c", 30);
        assert!(e.remove(b"a"), "c moves into a's slot");
        assert_eq!(
            (e.get(b"c"), e.get(b"b"), e.get(b"a")),
            (Some(30), Some(20), None)
        );
        assert_eq!(e.len(), 2);
        assert!(!e.remove(b"a"));
    }
}
