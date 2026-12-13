//! The public API, used the way a reader would use it: tune a lossy channel, run a protocol over it, read the cost.

use udp_sockets_reliable::{
    ChanCfg, GoBackN, Pkt, Rto, Sender, StopAndWait, is_timeout, new_rto, payload_of, run_protocol,
    udp_local,
};

fn lossy(loss: f64) -> ChanCfg {
    ChanCfg {
        loss,
        dup: 0.05,
        base_delay: 20,
        reorder: 0.05,
    }
}

#[test]
fn every_protocol_delivers_through_a_lossy_channel() {
    for p in ["stop-and-wait", "go-back-n", "selective-repeat"] {
        let r = run_protocol(p, 300, lossy(0.2), 42);
        assert_eq!(r.name, p);
        assert!(r.data_tx >= 300 && r.retx > 0 && r.fwd_dropped > 0, "{p}");
    }
}

#[test]
fn a_perfect_channel_needs_no_retransmission_from_selective_repeat() {
    let r = run_protocol(
        "selective-repeat",
        500,
        ChanCfg {
            loss: 0.0,
            dup: 0.0,
            base_delay: 20,
            reorder: 0.0,
        },
        1,
    );
    assert_eq!((r.data_tx, r.retx), (500, 0));
}

#[test]
fn the_same_seed_gives_the_same_run() {
    let a = run_protocol("go-back-n", 400, lossy(0.1), 7);
    let b = run_protocol("go-back-n", 400, lossy(0.1), 7);
    assert_eq!((a.ticks, a.data_tx, a.acks), (b.ticks, b.data_tx, b.acks));
}

#[test]
fn a_sender_is_driven_by_ticks_and_acks() {
    let mut gbn = GoBackN::new(3, 2);
    let mut out = Vec::new();
    gbn.on_tick(0, &mut out);
    assert_eq!(
        out,
        [
            Pkt::Data {
                seq: 0,
                payload: payload_of(0)
            },
            Pkt::Data {
                seq: 1,
                payload: payload_of(1)
            }
        ]
    );
    gbn.on_ack(41, 3, None);
    assert!(
        !gbn.done(),
        "message 2 was never sent, so it cannot be acked"
    );
    let mut sw: Box<dyn Sender> = Box::new(StopAndWait::new(1));
    sw.on_tick(0, &mut out);
    sw.on_ack(41, 1, None);
    assert!(sw.done());
}

#[test]
fn the_rto_starts_at_three_times_the_first_sample() {
    let mut r = Rto::new(1000.0, 1.0, 60_000.0);
    r.sample(50.0);
    assert_eq!(r.current(), 150);
    r.on_timeout();
    assert_eq!(r.current(), 300);
    assert_eq!(new_rto().current(), 200);
}

#[test]
fn a_loopback_socket_times_out_instead_of_blocking() {
    let s = udp_local();
    let mut buf = [0u8; 8];
    s.set_read_timeout(Some(std::time::Duration::from_millis(20)))
        .unwrap();
    assert!(is_timeout(&s.recv_from(&mut buf).unwrap_err()));
}
