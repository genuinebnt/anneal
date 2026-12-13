//! The public API, used the way a reader would use it: estimate a clock offset from one exchange, and read, check and
//! forward the two trace-context headers.

use clock_sync_and_trace_context::{
    TpError, TraceParent, TraceState, cristian_exchange, ntp_exchange,
};

#[test]
fn ntp_cancels_processing_time_and_is_exact_on_a_symmetric_path() {
    // client 3 ms behind, server 2 ms ahead: the true offset is 5 ms
    let (theta2, delay) = ntp_exchange(-3_000, 2_000, 4_000, 4_000, 7_000);
    assert_eq!(theta2, 2 * 5_000, "no asymmetry, no error");
    assert_eq!(delay, 8_000, "the server's 7 ms are not network delay");
    assert_eq!(cristian_exchange(-3_000, 2_000, 4_000, 4_000), 2 * 5_000);
}

#[test]
fn a_callee_continues_the_callers_trace() {
    let incoming = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";
    let tp = TraceParent::parse(incoming).unwrap();
    assert!(tp.sampled());
    let out = TraceParent {
        parent_id: 0x00f0_67aa_0ba9_02b7,
        ..tp
    };
    assert_eq!(
        out.to_string(),
        "00-0af7651916cd43dd8448eb211c80319c-00f067aa0ba902b7-01"
    );
    assert_eq!(
        TraceParent::parse("00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-1"),
        Err(TpError::TooShort)
    );
}

#[test]
fn tracestate_puts_the_newest_vendor_first() {
    let mut ts = TraceState::parse("rojo=00f067aa0ba902b7, congo=t61rcWkgMzE").unwrap();
    ts.set_front("acme", "span1");
    ts.set_front("rojo", "span2");
    assert_eq!(ts.keys(), ["rojo", "acme", "congo"]);
    assert_eq!(ts.header(), "rojo=span2,acme=span1,congo=t61rcWkgMzE");
}
