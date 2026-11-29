//! Stage 9, the commands. One table maps each name to its arity, whether it writes, and its handler. Each
//! handler is a method on [`Engine`], grouped by data type in the files below. The
//! argument parsers and reply helpers they all share live in [`engine`](crate::engine).

// One file of handlers per data type, in the order of the table below.
mod hashes; // HSET, HGET, ...
mod keys; // DEL, EXPIRE, TTL, RENAME, SCAN, ...
mod lists; // LPUSH, LRANGE, BLPOP, ...
mod pubsub; // SUBSCRIBE, PUBLISH, ...
mod server; // PING, INFO, DEBUG, ...
mod sets; // SADD, SINTER, ...
mod strings; // GET, SET, INCR, ...
mod transactions; // MULTI, EXEC, WATCH
mod zsets; // ZADD, ZRANGE, ZRANK, ...

use crate::engine::{Cmd, Engine};

macro_rules! table {
    ($( ($name:literal, $arity:expr, $w:expr, $f:ident) ),* $(,)?) => {
        pub(crate) static TABLE: &[Cmd] = &[ $( Cmd { name: $name, arity: $arity, write: $w, f: Engine::$f } ),* ];
    };
}

table! {
    // strings
    ("GET", 2, false, c_get), ("SET", -3, true, c_set), ("SETNX", 3, true, c_setnx), ("SETEX", 4, true, c_setex),
    ("GETSET", 3, true, c_getset), ("APPEND", 3, true, c_append), ("STRLEN", 2, false, c_strlen),
    ("INCR", 2, true, c_incr), ("DECR", 2, true, c_decr), ("INCRBY", 3, true, c_incrby), ("DECRBY", 3, true, c_decrby),
    ("MGET", -2, false, c_mget), ("MSET", -3, true, c_mset), ("GETRANGE", 4, false, c_getrange),
    // keys
    ("DEL", -2, true, c_del), ("EXISTS", -2, false, c_exists), ("EXPIRE", 3, true, c_expire), ("PEXPIRE", 3, true, c_pexpire),
    ("PEXPIREAT", 3, true, c_pexpireat), ("TTL", 2, false, c_ttl), ("PTTL", 2, false, c_pttl), ("PERSIST", 2, true, c_persist),
    ("TYPE", 2, false, c_type), ("KEYS", 2, false, c_keys), ("RENAME", 3, true, c_rename), ("SCAN", -2, false, c_scan),
    ("DBSIZE", 1, false, c_dbsize), ("FLUSHALL", 1, true, c_flushall),
    // lists
    ("LPUSH", -3, true, c_lpush), ("RPUSH", -3, true, c_rpush), ("LPOP", -2, true, c_lpop), ("RPOP", -2, true, c_rpop),
    ("LLEN", 2, false, c_llen), ("LRANGE", 4, false, c_lrange), ("LINDEX", 3, false, c_lindex), ("LTRIM", 4, true, c_ltrim),
    ("BLPOP", -3, true, c_blpop), ("BRPOP", -3, true, c_brpop),
    // hashes
    ("HSET", -4, true, c_hset), ("HGET", 3, false, c_hget), ("HDEL", -3, true, c_hdel), ("HGETALL", 2, false, c_hgetall),
    ("HINCRBY", 4, true, c_hincrby), ("HLEN", 2, false, c_hlen), ("HEXISTS", 3, false, c_hexists),
    ("HKEYS", 2, false, c_hkeys), ("HVALS", 2, false, c_hvals),
    // sets
    ("SADD", -3, true, c_sadd), ("SREM", -3, true, c_srem), ("SMEMBERS", 2, false, c_smembers),
    ("SISMEMBER", 3, false, c_sismember), ("SCARD", 2, false, c_scard), ("SINTER", -2, false, c_sinter),
    ("SUNION", -2, false, c_sunion), ("SDIFF", -2, false, c_sdiff),
    // sorted sets
    ("ZADD", -4, true, c_zadd), ("ZREM", -3, true, c_zrem), ("ZRANGE", -4, false, c_zrange), ("ZREVRANGE", -4, false, c_zrevrange),
    ("ZRANGEBYSCORE", -4, false, c_zrangebyscore), ("ZRANK", 3, false, c_zrank), ("ZREVRANK", 3, false, c_zrevrank),
    ("ZSCORE", 3, false, c_zscore), ("ZINCRBY", 4, true, c_zincrby), ("ZCARD", 2, false, c_zcard), ("ZCOUNT", 4, false, c_zcount),
    // pub/sub, transactions
    ("SUBSCRIBE", -2, false, c_subscribe), ("UNSUBSCRIBE", -1, false, c_unsubscribe), ("PSUBSCRIBE", -2, false, c_psubscribe),
    ("PUNSUBSCRIBE", -1, false, c_punsubscribe), ("PUBLISH", 3, false, c_publish),
    ("MULTI", 1, false, c_multi), ("EXEC", 1, false, c_exec), ("DISCARD", 1, false, c_discard),
    ("WATCH", -2, false, c_watch), ("UNWATCH", 1, false, c_unwatch),
    // server
    ("PING", -1, false, c_ping), ("ECHO", 2, false, c_echo), ("INFO", -1, false, c_info), ("COMMAND", -1, false, c_command),
    ("QUIT", -1, false, c_quit), ("DEBUG", -2, false, c_debug), ("SAVE", 1, false, c_save), ("BGSAVE", 1, false, c_bgsave),
    ("BGREWRITEAOF", 1, false, c_bgrewriteaof),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_holds_85_distinct_upper_case_commands() {
        let mut names: Vec<&str> = TABLE.iter().map(|c| c.name).collect();
        assert_eq!(names.len(), 85, "the header promises 85 commands");
        assert!(
            names
                .iter()
                .all(|n| n.chars().all(|c| c.is_ascii_uppercase()))
        );
        names.sort();
        names.dedup();
        assert_eq!(names.len(), 85, "a name appears twice");
    }
}
