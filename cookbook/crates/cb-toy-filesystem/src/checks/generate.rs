//! Seeded generators of random operations, paths and contents.

use crate::block::BS;
use crate::checks::model::{MNode, Model, Op};
use crate::device::MemDisk;
use crate::fault::Rng;
use crate::fs::Fs;
use crate::layout::{Geometry, ND, PPB};

pub(crate) struct GenCfg {
    pub(crate) max_len: u64,
    pub(crate) max_off: u64,
    pub(crate) deep_offsets: bool,
}
fn rand_name(rng: &mut Rng) -> &'static str {
    ["a", "b", "c", "d", "e"][rng.below(5) as usize]
}
fn rand_path(rng: &mut Rng, m: &Model) -> String {
    let keys: Vec<&String> = m.nodes.keys().collect();
    match rng.below(10) {
        0..=4 if !keys.is_empty() => keys[rng.below(keys.len() as u64) as usize].clone(),
        5..=7 => {
            // a new name under an existing directory (or the root)
            let dirs: Vec<&&String> = keys.iter().filter(|k| m.nodes[**k] == MNode::Dir).collect();
            let base = if dirs.is_empty() || rng.chance(30) {
                String::new()
            } else {
                (*dirs[rng.below(dirs.len() as u64) as usize]).clone()
            };
            format!("{base}/{}", rand_name(rng))
        }
        _ => (0..1 + rng.below(3))
            .map(|_| format!("/{}", rand_name(rng)))
            .collect(),
    }
}
fn rand_bytes(rng: &mut Rng, n: usize) -> Vec<u8> {
    let tag = 1 + rng.below(250) as u8;
    (0..n)
        .map(|i| tag.wrapping_add((i * 7) as u8) | 1)
        .collect()
}
pub(crate) fn gen_op(rng: &mut Rng, m: &Model, cfg: &GenCfg, allow_read: bool) -> Op {
    loop {
        let r = rng.below(100);
        let p = rand_path(rng, m);
        let off = |rng: &mut Rng| match rng.below(100) {
            0..=34 => 0,
            35..=79 => rng.below(cfg.max_off),
            80..=94 => (rng.below(16) * BS as u64)
                .saturating_sub(rng.below(3))
                .min(cfg.max_off),
            _ if cfg.deep_offsets && rng.chance(50) => {
                (ND as u64 + PPB) * BS as u64 + rng.below(3 * BS as u64)
            }
            _ => rng.below(cfg.max_off),
        };
        return match r {
            0..=17 => Op::Create(p),
            18..=27 => Op::Mkdir(p),
            28..=52 => {
                let o = off(rng);
                let len = if rng.chance(70) {
                    rng.below(cfg.max_len.min(2000))
                } else {
                    rng.below(cfg.max_len)
                } as usize;
                Op::Write(p, o, rand_bytes(rng, len))
            }
            53..=66 => {
                if !allow_read {
                    continue;
                }
                Op::Read(p, off(rng), rng.below(20000) as usize)
            }
            67..=73 => Op::Truncate(p, if rng.chance(30) { 0 } else { off(rng) }),
            74..=80 => Op::Unlink(p),
            81..=85 => Op::Rmdir(p),
            86..=93 => Op::Rename(p, rand_path(rng, m)),
            _ => Op::Link(p, rand_path(rng, m)),
        };
    }
}

pub(crate) fn new_mem_fs(total: u64, inodes: u32) -> Fs<MemDisk> {
    Fs::format(
        MemDisk::new(total),
        &Geometry {
            total_blocks: total,
            inode_count: inodes,
            journal_blocks: 64,
        },
    )
    .unwrap()
}
