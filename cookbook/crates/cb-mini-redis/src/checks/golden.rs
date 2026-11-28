//! Golden transcripts: send the RESP bytes of each command over a raw socket and expect EXACTLY these bytes back.

use std::net::SocketAddr;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::checks::Report;
use crate::checks::support::{mem_server, n};
use crate::client::{Client, IO_TIMEOUT};
use crate::protocol::encode_cmd;

/// Raw-socket transcript check: send the RESP encoding of each command, read EXACTLY the expected bytes.
pub(crate) async fn golden(addr: SocketAddr, family: &str, steps: &[(&[&str], &str)]) {
    let mut s = TcpStream::connect(addr).await.unwrap();
    for (cmd, want) in steps {
        s.write_all(&encode_cmd(cmd)).await.unwrap();
        let mut got = vec![0u8; want.len()];
        tokio::time::timeout(IO_TIMEOUT, s.read_exact(&mut got))
            .await
            .unwrap_or_else(|_| panic!("[{family}] {cmd:?}: timed out"))
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&got), *want, "[{family}] {cmd:?}");
    }
}

pub async fn t_golden() -> Report {
    let mut out = Report::new();
    let (srv, _) = mem_server().await;
    let a = srv.addr;
    golden(
        a,
        "strings",
        &[
            (&["SET", "a", "1"], "+OK\r\n"),
            (&["GET", "a"], "$1\r\n1\r\n"),
            (&["SET", "a", "2", "NX"], "$-1\r\n"),
            (&["SET", "b", "x", "XX"], "$-1\r\n"),
            (&["INCR", "a"], ":2\r\n"),
            (&["APPEND", "a", "5"], ":2\r\n"),
            (&["GETRANGE", "a", "0", "0"], "$1\r\n2\r\n"),
            (&["STRLEN", "a"], ":2\r\n"),
            (&["GETSET", "a", "z"], "$2\r\n25\r\n"),
            (&["MSET", "x", "1", "y", "2"], "+OK\r\n"),
            (
                &["MGET", "x", "nokey", "y"],
                "*3\r\n$1\r\n1\r\n$-1\r\n$1\r\n2\r\n",
            ),
            (
                &["INCR", "a"],
                "-ERR value is not an integer or out of range\r\n",
            ),
            (&["SETNX", "x", "9"], ":0\r\n"),
            (&["DECRBY", "x", "5"], ":-4\r\n"),
            (&["SETEX", "e", "10", "v"], "+OK\r\n"),
            (&["TTL", "e"], ":10\r\n"),
        ],
    )
    .await;
    golden(
        a,
        "keys",
        &[
            (&["EXISTS", "x", "y", "q"], ":2\r\n"),
            (&["EXPIRE", "x", "100"], ":1\r\n"),
            (&["TTL", "x"], ":100\r\n"),
            (&["PTTL", "nokey"], ":-2\r\n"),
            (&["PERSIST", "x"], ":1\r\n"),
            (&["TTL", "x"], ":-1\r\n"),
            (&["TYPE", "x"], "+string\r\n"),
            (&["TYPE", "nokey"], "+none\r\n"),
            (&["RENAME", "x", "w"], "+OK\r\n"),
            (&["KEYS", "w*"], "*1\r\n$1\r\nw\r\n"),
            (&["RENAME", "nokey", "q"], "-ERR no such key\r\n"),
            (&["DEL", "w", "y", "w"], ":2\r\n"),
            (
                &["SCAN", "0"],
                "*2\r\n$1\r\n0\r\n*2\r\n$1\r\na\r\n$1\r\ne\r\n",
            ),
            (&["DBSIZE"], ":2\r\n"),
            (&["FLUSHALL"], "+OK\r\n"),
            (&["DBSIZE"], ":0\r\n"),
        ],
    )
    .await;
    golden(
        a,
        "lists",
        &[
            (&["RPUSH", "l", "a", "b", "c"], ":3\r\n"),
            (&["LPUSH", "l", "z"], ":4\r\n"),
            (
                &["LRANGE", "l", "0", "-1"],
                "*4\r\n$1\r\nz\r\n$1\r\na\r\n$1\r\nb\r\n$1\r\nc\r\n",
            ),
            (&["LINDEX", "l", "-1"], "$1\r\nc\r\n"),
            (&["LPOP", "l"], "$1\r\nz\r\n"),
            (&["RPOP", "l", "2"], "*2\r\n$1\r\nc\r\n$1\r\nb\r\n"),
            (&["LLEN", "l"], ":1\r\n"),
            (&["LTRIM", "l", "1", "0"], "+OK\r\n"),
            (&["EXISTS", "l"], ":0\r\n"),
            (&["LPOP", "l"], "$-1\r\n"),
            (&["LPOP", "l", "2"], "*-1\r\n"),
            (&["RPUSH", "q", "1"], ":1\r\n"),
            (&["BLPOP", "q", "0"], "*2\r\n$1\r\nq\r\n$1\r\n1\r\n"),
        ],
    )
    .await;
    golden(
        a,
        "hashes",
        &[
            (&["HSET", "h", "f", "v", "g", "w"], ":2\r\n"),
            (&["HGET", "h", "f"], "$1\r\nv\r\n"),
            (
                &["HGETALL", "h"],
                "*4\r\n$1\r\nf\r\n$1\r\nv\r\n$1\r\ng\r\n$1\r\nw\r\n",
            ),
            (&["HINCRBY", "h", "n", "5"], ":5\r\n"),
            (&["HLEN", "h"], ":3\r\n"),
            (&["HDEL", "h", "f", "nope"], ":1\r\n"),
            (&["HEXISTS", "h", "f"], ":0\r\n"),
            (&["HGET", "h", "nope"], "$-1\r\n"),
            (
                &["HINCRBY", "h", "g", "1"],
                "-ERR hash value is not an integer\r\n",
            ),
        ],
    )
    .await;
    golden(
        a,
        "sets",
        &[
            (&["SADD", "s", "b", "a", "a"], ":2\r\n"),
            (&["SMEMBERS", "s"], "*2\r\n$1\r\na\r\n$1\r\nb\r\n"),
            (&["SISMEMBER", "s", "a"], ":1\r\n"),
            (&["SCARD", "s"], ":2\r\n"),
            (&["SADD", "t", "b", "c"], ":2\r\n"),
            (&["SINTER", "s", "t"], "*1\r\n$1\r\nb\r\n"),
            (
                &["SUNION", "s", "t"],
                "*3\r\n$1\r\na\r\n$1\r\nb\r\n$1\r\nc\r\n",
            ),
            (&["SDIFF", "s", "t"], "*1\r\n$1\r\na\r\n"),
            (&["SREM", "s", "a"], ":1\r\n"),
        ],
    )
    .await;
    golden(
        a,
        "zsets",
        &[
            (&["ZADD", "z", "1", "a", "2", "b", "3", "c"], ":3\r\n"),
            (
                &["ZRANGE", "z", "0", "-1", "WITHSCORES"],
                "*6\r\n$1\r\na\r\n$1\r\n1\r\n$1\r\nb\r\n$1\r\n2\r\n$1\r\nc\r\n$1\r\n3\r\n",
            ),
            (&["ZREVRANGE", "z", "0", "0"], "*1\r\n$1\r\nc\r\n"),
            (
                &["ZRANGEBYSCORE", "z", "(1", "+inf"],
                "*2\r\n$1\r\nb\r\n$1\r\nc\r\n",
            ),
            (&["ZRANK", "z", "c"], ":2\r\n"),
            (&["ZSCORE", "z", "b"], "$1\r\n2\r\n"),
            (&["ZINCRBY", "z", "1.5", "a"], "$3\r\n2.5\r\n"),
            (&["ZRANK", "z", "a"], ":1\r\n"),
            (&["ZCARD", "z"], ":3\r\n"),
            (&["ZREM", "z", "b"], ":1\r\n"),
            (&["ZSCORE", "z", "nope"], "$-1\r\n"),
            (&["ZCOUNT", "z", "-inf", "+inf"], ":2\r\n"),
            (
                &["ZADD", "z", "abc", "m"],
                "-ERR value is not a valid float\r\n",
            ),
        ],
    )
    .await;
    golden(
        a,
        "errors",
        &[
            (&["SET", "str", "x"], "+OK\r\n"),
            (
                &["LPUSH", "str", "a"],
                "-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
            ),
            (
                &["HGET", "z", "f"],
                "-WRONGTYPE Operation against a key holding the wrong kind of value\r\n",
            ),
            (&["FOO", "1"], "-ERR unknown command 'FOO'\r\n"),
            (
                &["GET"],
                "-ERR wrong number of arguments for 'get' command\r\n",
            ),
            (
                &["SET", "k", "v", "EX", "0"],
                "-ERR invalid expire time in 'set' command\r\n",
            ),
            (&["SET", "k", "v", "NX", "XX"], "-ERR syntax error\r\n"),
            (&["PING"], "+PONG\r\n"),
            (&["PING", "hi"], "$2\r\nhi\r\n"),
            (&["ECHO", "hey"], "$3\r\nhey\r\n"),
        ],
    )
    .await;
    golden(a, "transactions", &[
        (&["MULTI"], "+OK\r\n"), (&["SET", "tk", "1"], "+QUEUED\r\n"), (&["INCR", "tk"], "+QUEUED\r\n"), (&["LPUSH", "tk", "x"], "+QUEUED\r\n"),
        (&["EXEC"], "*3\r\n+OK\r\n:2\r\n-WRONGTYPE Operation against a key holding the wrong kind of value\r\n"),
        (&["DISCARD"], "-ERR DISCARD without MULTI\r\n"), (&["MULTI"], "+OK\r\n"), (&["MULTI"], "-ERR MULTI calls can not be nested\r\n"),
        (&["FOO"], "-ERR unknown command 'FOO'\r\n"), (&["EXEC"], "-EXECABORT Transaction discarded because of previous errors.\r\n"),
    ]).await;
    // pub/sub transcript: two sockets
    let mut sub = TcpStream::connect(a).await.unwrap();
    let mut pubr = Client::connect(a).await.unwrap();
    let read = async |s: &mut TcpStream, want: &str| {
        let mut got = vec![0u8; want.len()];
        tokio::time::timeout(IO_TIMEOUT, s.read_exact(&mut got))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&got), want);
    };
    sub.write_all(&encode_cmd(&["SUBSCRIBE", "c"]))
        .await
        .unwrap();
    read(&mut sub, "*3\r\n$9\r\nsubscribe\r\n$1\r\nc\r\n:1\r\n").await;
    sub.write_all(&encode_cmd(&["PSUBSCRIBE", "n*"]))
        .await
        .unwrap();
    read(&mut sub, "*3\r\n$10\r\npsubscribe\r\n$2\r\nn*\r\n:2\r\n").await;
    assert_eq!(pubr.cmd(&["PUBLISH", "c", "hi"]).await.unwrap(), n(1));
    assert_eq!(pubr.cmd(&["PUBLISH", "news", "x"]).await.unwrap(), n(1));
    assert_eq!(pubr.cmd(&["PUBLISH", "other", "x"]).await.unwrap(), n(0));
    read(&mut sub, "*3\r\n$7\r\nmessage\r\n$1\r\nc\r\n$2\r\nhi\r\n").await;
    read(
        &mut sub,
        "*4\r\n$8\r\npmessage\r\n$2\r\nn*\r\n$4\r\nnews\r\n$1\r\nx\r\n",
    )
    .await;
    sub.write_all(&encode_cmd(&["PING"])).await.unwrap();
    read(&mut sub, "*2\r\n$4\r\npong\r\n$0\r\n\r\n").await;
    sub.write_all(&encode_cmd(&["GET", "k"])).await.unwrap();
    read(&mut sub, "-ERR Can't execute 'get': only (P)SUBSCRIBE / (P)UNSUBSCRIBE / PING / QUIT are allowed in this context\r\n").await;
    sub.write_all(&encode_cmd(&["UNSUBSCRIBE"])).await.unwrap();
    read(&mut sub, "*3\r\n$11\r\nunsubscribe\r\n$1\r\nc\r\n:1\r\n").await;
    sub.write_all(&encode_cmd(&["PUNSUBSCRIBE"])).await.unwrap();
    read(&mut sub, "*3\r\n$12\r\npunsubscribe\r\n$2\r\nn*\r\n:0\r\n").await;
    sub.write_all(&encode_cmd(&["GET", "k"])).await.unwrap(); // back to normal mode
    read(&mut sub, "$-1\r\n").await;
    srv.shutdown().await.unwrap();
    out.push("  golden transcripts: 9 families, byte-exact replies incl. errors, WRONGTYPE, EXECABORT, subscriber mode".to_string());
    out
}
