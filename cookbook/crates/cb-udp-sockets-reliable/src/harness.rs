//! Run one protocol over two simulated channels (data forward, acks back) until every message is acknowledged, then
//! check the delivered stream against the exact oracle: every message, once, in order.

use crate::channel::{ChanCfg, Channel, Pkt, Rng};
use crate::go_back_n::GoBackN;
use crate::protocol::{InOrderReceiver, Receiver, Sender, SrReceiver, payload_of};
use crate::selective_repeat::SelectiveRepeat;
use crate::stop_and_wait::StopAndWait;

/// What one run cost: virtual time, data packets sent and resent, acks, forward drops, and the final timer state.
pub struct RunResult {
    pub name: &'static str,
    pub loss: f64,
    pub ticks: u64,
    pub data_tx: u64,
    pub retx: u64,
    pub acks: u64,
    pub fwd_dropped: u64,
    pub final_rto: u64,
    pub srtt: f64,
}

pub(crate) fn run(
    name: &'static str,
    n: u32,
    cfg: ChanCfg,
    seed: u64,
    mut tx: Box<dyn Sender>,
    mut rx: Box<dyn Receiver>,
) -> RunResult {
    let mut rng = Rng::new(seed);
    let mut fwd = Channel::new(cfg);
    let mut back = Channel::new(cfg);
    let mut delivered: Vec<u64> = Vec::with_capacity(n as usize);
    let mut now = 0u64;
    let mut out = Vec::new();
    while !tx.done() {
        now += 1;
        assert!(now < 20_000_000, "{name}: simulation did not converge");
        while let Some(p) = fwd.recv(now) {
            if let Pkt::Data { seq, payload } = p
                && let Some(ack) = rx.on_data(seq, payload, &mut delivered)
            {
                back.send(now, ack, &mut rng);
            }
        }
        while let Some(p) = back.recv(now) {
            if let Pkt::Ack { cum, sel } = p {
                tx.on_ack(now, cum, sel);
            }
        }
        out.clear();
        tx.on_tick(now, &mut out);
        for p in out.drain(..) {
            fwd.send(now, p, &mut rng);
        }
    }
    // The exact oracle: every message, once, in order.
    let want: Vec<u64> = (0..n).map(payload_of).collect();
    assert_eq!(delivered.len(), want.len(), "{name}: wrong delivered count");
    assert!(delivered == want, "{name}: payload mismatch or reordering");
    let s = tx.stats();
    RunResult {
        name,
        loss: cfg.loss,
        ticks: now,
        data_tx: s.data_tx,
        retx: s.retx,
        acks: back.sent,
        fwd_dropped: fwd.dropped,
        final_rto: tx.rto().rto as u64,
        srtt: tx.rto().srtt.unwrap_or(0.0),
    }
}

pub fn run_protocol(proto: &'static str, n: u32, cfg: ChanCfg, seed: u64) -> RunResult {
    const WIN: u32 = 16;
    match proto {
        "stop-and-wait" => run(
            proto,
            n,
            cfg,
            seed,
            Box::new(StopAndWait::new(n)),
            Box::new(InOrderReceiver { expected: 0 }),
        ),
        "go-back-n" => run(
            proto,
            n,
            cfg,
            seed,
            Box::new(GoBackN::new(n, WIN)),
            Box::new(InOrderReceiver { expected: 0 }),
        ),
        _ => run(
            proto,
            n,
            cfg,
            seed,
            Box::new(SelectiveRepeat::new(n, WIN)),
            Box::new(SrReceiver {
                base: 0,
                win: WIN,
                buf: vec![None; n as usize],
            }),
        ),
    }
}
