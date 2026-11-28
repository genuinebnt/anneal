//! The random command generators for the model test, and the loop that runs one data type against the model.

use std::collections::BTreeMap;

use crate::checks::model::Model;
use crate::checks::support::{mem_server, n};
use crate::client::Client;
use crate::clock::{Clock, Rng};
use crate::protocol::Frame;

fn gen_cmd(rng: &mut Rng, kind: &str, pfx: &str) -> Vec<String> {
    let key = |rng: &mut Rng| format!("{pfx}{}", rng.below(5));
    let val = |rng: &mut Rng| format!("v{}", rng.below(8));
    let small = |rng: &mut Rng| (rng.below(12) as i64 - 6).to_string();
    let mem = |rng: &mut Rng| format!("m{}", rng.below(10));
    let score = |rng: &mut Rng| (rng.below(21) as i64 - 10).to_string();
    let bound = |rng: &mut Rng| match rng.below(6) {
        0 => "-inf".to_string(),
        1 => "+inf".into(),
        2 => format!("({}", rng.below(21) as i64 - 10),
        _ => score(rng),
    };
    let k = key(rng);
    let mut c: Vec<String> = match kind {
        "str" => match rng.below(16) {
            0 | 1 => {
                let v = if rng.chance(50) { small(rng) } else { val(rng) };
                let mut c = vec!["SET".into(), k, v];
                match rng.below(8) {
                    0 => c.push("NX".into()),
                    1 => c.push("XX".into()),
                    2 => c.extend(["PX".into(), (50 + rng.below(1500)).to_string()]),
                    3 => c.extend(["EX".into(), (1 + rng.below(3)).to_string()]),
                    4 => c.push("KEEPTTL".into()),
                    _ => {}
                }
                c
            }
            2 => vec!["GET".into(), k],
            3 => vec!["GETSET".into(), k, small(rng)],
            4 => vec!["SETNX".into(), k, small(rng)],
            5 => vec!["APPEND".into(), k, small(rng).replace('-', "")],
            6 => vec!["STRLEN".into(), k],
            7 => vec!["INCR".into(), k],
            8 => vec!["DECR".into(), k],
            9 => vec!["INCRBY".into(), k, small(rng)],
            10 => vec!["DECRBY".into(), k, small(rng)],
            11 => vec!["MSET".into(), k, small(rng), key(rng), val(rng)],
            12 => vec!["MGET".into(), k, key(rng), key(rng)],
            13 => vec!["GETRANGE".into(), k, small(rng), small(rng)],
            14 => vec!["SET".into(), k, i64::MAX.to_string()],
            _ => vec!["INCR".into(), k],
        },
        "list" => match rng.below(10) {
            0 | 1 => vec!["LPUSH".into(), k, val(rng), val(rng)],
            2 | 3 => vec!["RPUSH".into(), k, val(rng)],
            4 => vec![if rng.chance(50) { "LPOP" } else { "RPOP" }.into(), k],
            5 => vec![
                if rng.chance(50) { "LPOP" } else { "RPOP" }.into(),
                k,
                rng.below(4).to_string(),
            ],
            6 => vec!["LLEN".into(), k],
            7 => vec!["LRANGE".into(), k, small(rng), small(rng)],
            8 => vec!["LINDEX".into(), k, small(rng)],
            _ => vec!["LTRIM".into(), k, small(rng), small(rng)],
        },
        "hash" => match rng.below(8) {
            0 | 1 => vec!["HSET".into(), k, mem(rng), val(rng), mem(rng), small(rng)],
            2 => vec!["HGET".into(), k, mem(rng)],
            3 => vec!["HDEL".into(), k, mem(rng), mem(rng)],
            4 => vec!["HGETALL".into(), k],
            5 => vec!["HINCRBY".into(), k, mem(rng), small(rng)],
            6 => vec!["HLEN".into(), k],
            _ => vec!["HEXISTS".into(), k, mem(rng)],
        },
        "set" => match rng.below(9) {
            0 | 1 => vec!["SADD".into(), k, mem(rng), mem(rng)],
            2 => vec!["SREM".into(), k, mem(rng), mem(rng)],
            3 => vec!["SMEMBERS".into(), k],
            4 => vec!["SISMEMBER".into(), k, mem(rng)],
            5 => vec!["SCARD".into(), k],
            6 => vec!["SINTER".into(), k, key(rng)],
            7 => vec!["SUNION".into(), k, key(rng), key(rng)],
            _ => vec!["SDIFF".into(), k, key(rng)],
        },
        "zset" => match rng.below(14) {
            0..=2 => vec!["ZADD".into(), k, score(rng), mem(rng), score(rng), mem(rng)],
            3 => vec!["ZREM".into(), k, mem(rng)],
            4 | 5 => {
                let mut c = vec![
                    if rng.chance(50) {
                        "ZRANGE"
                    } else {
                        "ZREVRANGE"
                    }
                    .into(),
                    k,
                    small(rng),
                    small(rng),
                ];
                if rng.chance(50) {
                    c.push("WITHSCORES".into())
                }
                c
            }
            6 | 7 => {
                let mut c = vec!["ZRANGEBYSCORE".into(), k, bound(rng), bound(rng)];
                if rng.chance(40) {
                    c.push("WITHSCORES".into())
                }
                if rng.chance(40) {
                    c.extend([
                        "LIMIT".into(),
                        rng.below(3).to_string(),
                        (rng.below(4) as i64 - 1).to_string(),
                    ])
                }
                c
            }
            8 => vec![
                if rng.chance(50) { "ZRANK" } else { "ZREVRANK" }.into(),
                k,
                mem(rng),
            ],
            9 => vec!["ZSCORE".into(), k, mem(rng)],
            10 | 11 => vec!["ZINCRBY".into(), k, small(rng), mem(rng)],
            12 => vec!["ZCARD".into(), k],
            _ => vec!["ZCOUNT".into(), k, bound(rng), bound(rng)],
        },
        // keys: create values of every type, then use the type-agnostic commands on them
        _ => match rng.below(14) {
            0 => vec!["SET".into(), k, val(rng)],
            1 => vec!["RPUSH".into(), k, val(rng)],
            2 => vec!["HSET".into(), k, mem(rng), val(rng)],
            3 => vec!["SADD".into(), k, mem(rng)],
            4 => vec!["ZADD".into(), k, score(rng), mem(rng)],
            5 => vec!["DEL".into(), k, key(rng)],
            6 => vec!["EXISTS".into(), k, key(rng), k_dup(rng, pfx)],
            7 => vec![
                if rng.chance(50) { "EXPIRE" } else { "PEXPIRE" }.into(),
                k,
                (rng.below(3) as i64 * if rng.chance(50) { 1 } else { 400 } - 1).to_string(),
            ],
            8 => vec![if rng.chance(50) { "TTL" } else { "PTTL" }.into(), k],
            9 => vec!["PERSIST".into(), k],
            10 => vec!["TYPE".into(), k],
            11 => vec![
                "KEYS".into(),
                if rng.chance(50) {
                    format!("{pfx}[0-2]")
                } else {
                    format!("{pfx}*")
                },
            ],
            12 => vec!["RENAME".into(), k, key(rng)],
            _ => vec!["EXPIRE".into(), k, "1".into()],
        },
    };
    // 4% of the time use a command of ANOTHER type on this key: expect WRONGTYPE (or the right answer on a fresh key)
    if kind != "keys" && rng.chance(10) {
        c = vec!["DEL".into(), key(rng)]; // otherwise a foreign-typed key would stay wrong-typed for the rest of the run
    } else if kind != "keys" && rng.chance(5) {
        let other = ["str", "list", "hash", "set", "zset"][rng.below(5) as usize];
        if other != kind {
            c = gen_cmd(rng, other, pfx);
        }
    }
    c
}

fn k_dup(rng: &mut Rng, pfx: &str) -> String {
    format!("{pfx}{}", rng.below(5))
}

pub async fn model_run(kind: &str, seed: u64, total: usize) -> (usize, usize) {
    let (srv, clock) = mem_server().await;
    let mut c = Client::connect(srv.addr).await.unwrap();
    let (mut m, mut rng) = (
        Model {
            keys: BTreeMap::new(),
            now: clock.now_ms(),
        },
        Rng(seed),
    );
    let pfx = format!("{kind}:");
    let (mut done, mut nonnull, mut errors) = (0, 0, 0);
    while done < total {
        let size = 250.min(total - done);
        let cmds: Vec<Vec<String>> = (0..size).map(|_| gen_cmd(&mut rng, kind, &pfx)).collect();
        let want: Vec<Frame> = cmds.iter().map(|x| m.apply(x)).collect();
        let got = c.pipeline(&cmds).await.unwrap();
        for (i, (w, g)) in want.iter().zip(&got).enumerate() {
            assert_eq!(w, g, "[{kind}] command #{} {:?}", done + i, cmds[i]);
            nonnull += !matches!(g, Frame::Null | Frame::NullArray | Frame::Error(_)) as usize;
            errors += matches!(g, Frame::Error(_)) as usize;
        }
        done += size;
        if rng.chance(70) {
            let dt = rng.below(500); // time passes only BETWEEN batches, so server and model agree on "now"
            clock.advance(dt);
            m.now += dt;
        }
        if rng.chance(15) {
            c.cmd(&["DEBUG", "SWEEP"]).await.unwrap();
            m.keys.retain(|_, (_, e)| !e.is_some_and(|t| t <= m.now));
            assert_eq!(
                c.cmd(&["DBSIZE"]).await.unwrap(),
                n(m.keys.len() as i64),
                "[{kind}] DBSIZE after sweep"
            );
        }
    }
    srv.shutdown().await.unwrap();
    (nonnull, errors)
}
