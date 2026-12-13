//! Random schedules for the convergence suite, and the interleaving experiment: several authors type a run each into
//! one gap, and no run may end up split.

use std::fmt::Write as _;

use crate::engine::{Engine, Op, Rep};
use crate::fugue::FugueDoc;
use crate::peer::Peer;
use crate::yata::Yata;

pub(crate) struct Rng(u64);
impl Rng {
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n.max(1)
    }
    pub(crate) fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
}

pub(crate) const WORDS: [&str; 8] = ["alpha ", "beta ", "gamma ", "delta", "x", "yz", " ", "\n"];
pub(crate) fn random_action<E: Engine>(p: &mut Peer<E>, rng: &mut Rng) -> Vec<Op> {
    let len = p.eng.len();
    match rng.below(100) {
        0..=44 => {
            let idx = rng.below(len + 1);
            let t = WORDS[rng.below(WORDS.len())];
            p.type_text(idx, t)
        }
        45..=64 if len > 0 => {
            let idx = rng.below(len);
            let n = 1 + rng.below((len - idx).min(5));
            p.delete_range(idx, n)
        }
        65..=74 => p.undo_one(),
        75..=79 => p.redo_one(),
        80..=89 => {
            let mut cs: Vec<char> = p.eng.text().chars().collect();
            if !cs.is_empty() {
                let i = rng.below(cs.len());
                cs[i] = 'Q';
            }
            if rng.chance(50) {
                cs.push('!');
            }
            p.set_text(&cs.into_iter().collect::<String>())
        }
        _ => {
            let idx = rng.below(len + 1);
            p.type_text(idx, "ab")
        }
    }
}
/// n peers produce ops; every op is queued for every other peer (maybe twice); deliveries pick random queue entries.
fn schedule<E: Engine>(seed: u64) -> Vec<Op> {
    let mut rng = Rng::new(seed);
    let n = 3 + rng.below(3);
    let mut peers: Vec<Peer<E>> = (1..=n as u32).map(Peer::new).collect();
    let mut queue: Vec<(usize, Op)> = vec![];
    let mut all_ops = vec![];
    for _ in 0..40 + rng.below(60) {
        let a = rng.below(n);
        if rng.chance(65) {
            let ops = random_action(&mut peers[a], &mut rng);
            for op in &ops {
                for b in (0..n).filter(|b| *b != a) {
                    queue.push((b, op.clone()));
                    if rng.chance(15) {
                        queue.push((b, op.clone()));
                    }
                }
            }
            all_ops.extend(ops);
        } else if !queue.is_empty() {
            let (to, op) = queue.swap_remove(rng.below(queue.len()));
            peers[to].receive(&op);
        }
    }
    while !queue.is_empty() {
        let (to, op) = queue.swap_remove(rng.below(queue.len()));
        peers[to].receive(&op);
    }
    let t0 = peers[0].eng.text();
    for p in &peers {
        p.eng.check_structure();
        assert!(
            p.pending.is_empty(),
            "{}: ops stuck in the causal buffer (seed {seed})",
            E::NAME
        );
        assert_eq!(
            p.eng.text(),
            t0,
            "{}: replicas diverged (seed {seed})",
            E::NAME
        );
        assert_eq!(
            p.eng.visible_ids(),
            peers[0].eng.visible_ids(),
            "{}: id order diverged (seed {seed})",
            E::NAME
        );
    }
    all_ops
}
fn convergence_suite<E: Engine>(n: u64) -> usize {
    (0..n).map(|s| schedule::<E>(s * 31 + 7).len()).sum()
}

/// 2..=4 authors with random ids concurrently type a run each into the same random gap of a shared random base text, forward or backward
/// (every char at the same index). Returns true if any author's run does not end up contiguous.
fn interleave_trial<E: Engine>(seed: u64, backward: bool) -> bool {
    let mut rng = Rng::new(seed);
    let authors = 2 + rng.below(3);
    let mut ids: Vec<Rep> = (1..=9).collect();
    let mut peers: Vec<Peer<E>> = (0..authors)
        .map(|_| Peer::new(ids.swap_remove(rng.below(ids.len()))))
        .collect();
    // the base text is written by a tenth replica so that author ids stay free to be in any order
    let mut writer = Peer::<E>::new(10);
    let mut base = vec![];
    for _ in 0..1 + rng.below(6) {
        let at = rng.below(writer.eng.len() + 1);
        base.extend(writer.type_text(at, "."));
    }
    peers
        .iter_mut()
        .for_each(|p| base.iter().for_each(|o| p.receive(o)));
    let gap = rng.below(writer.eng.len() + 1);
    let mut all: Vec<Vec<Op>> = vec![];
    for p in &mut peers {
        let len = 2 + rng.below(8);
        all.push(
            (0..len)
                .map(|k| {
                    let id = p.fresh();
                    p.eng
                        .local_insert(id, gap + if backward { 0 } else { k }, 'a')
                })
                .collect(),
        );
    }
    for (i, p) in peers.iter_mut().enumerate() {
        let mut others: Vec<usize> = (0..authors).filter(|j| *j != i).collect();
        while !others.is_empty() {
            let j = others.swap_remove(rng.below(others.len()));
            all[j].iter().for_each(|o| p.receive(o));
        }
    }
    let order = peers[0].eng.visible_ids();
    assert!(
        peers.iter().all(|p| p.eng.visible_ids() == order),
        "{}: diverged in interleave trial {seed}",
        E::NAME
    );
    all.iter().any(|run| {
        let pos: Vec<usize> = run
            .iter()
            .filter_map(|o| {
                if let Op::Ins { id, .. } = o {
                    order.iter().position(|x| x == id)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(pos.len(), run.len(), "a typed char is missing");
        pos.iter().max().unwrap() - pos.iter().min().unwrap() + 1 != run.len()
    })
}
fn interleave_count<E: Engine>() -> (usize, usize) {
    (0..300u64).fold((0, 0), |r, k| {
        (
            r.0 + interleave_trial::<E>(k, false) as usize,
            r.1 + interleave_trial::<E>(k, true) as usize,
        )
    })
}

/// The convergence suite on Fugue: `n` random schedules. Returns how many ops they made.
pub fn fugue_convergence(n: u64) -> usize {
    convergence_suite::<FugueDoc>(n)
}

/// The convergence suite on YATA: `n` random schedules. Returns how many ops they made.
pub fn yata_convergence(n: u64) -> usize {
    convergence_suite::<Yata>(n)
}

/// Concurrent typing into one gap, 300 seeded trials per direction and engine: no run may end up interleaved.
pub fn interleaving() -> String {
    let mut report = String::new();
    writeln!(report,
        "Concurrent typing into one gap (300 seeded trials per direction, 2-4 authors, runs of 2-9 chars): trials with an interleaved run"
    ).unwrap();
    for (name, f) in [
        (
            "Fugue",
            interleave_count::<FugueDoc> as fn() -> (usize, usize),
        ),
        ("YATA", interleave_count::<Yata>),
    ] {
        let (fw, bw) = f();
        writeln!(report, "  {name:<6} forward {fw:3}  backward {bw:3}").unwrap();
        assert_eq!(
            (fw, bw),
            (0, 0),
            "{name} must keep each run contiguous when all runs start from the same state"
        );
    }
    writeln!(report,
        "  (all authors start from one shared state here; that is not enough to make YATA interleave. RGA and Logoot do: see crdt_todo_app_no_db)"
    ).unwrap();
    report
}
