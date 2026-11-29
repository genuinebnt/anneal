//! Checks 4 and 5: gRPC framing survives any chunking, and calls in all four streaming modes behave, including
//! backpressure, trailers, the deadline and cancellation.

use crate::Rng;
use crate::grpc::{
    Code, Deframer, encode_timeout, frame_message, parse_timeout, percent_decode, percent_encode,
};
use crate::streaming::{Mode, WINDOW, call};

pub fn framing_test() -> String {
    assert_eq!(
        frame_message(&[0x08, 0x96, 0x01]),
        [0, 0, 0, 0, 3, 0x08, 0x96, 0x01]
    );
    let mut r = Rng(3);
    for _ in 0..2000 {
        let messages: Vec<Vec<u8>> = (0..r.below(6))
            .map(|_| (0..r.below(300)).map(|_| r.next() as u8).collect())
            .collect();
        let stream: Vec<u8> = messages.iter().flat_map(|m| frame_message(m)).collect();
        let (mut d, mut got, mut at) = (Deframer::default(), vec![], 0);
        while at < stream.len() {
            let largest = if r.below(2) == 0 { 4 } else { 700 }; // mostly tiny splits, sometimes several messages at once
            let n = (1 + r.below(largest) as usize).min(stream.len() - at);
            got.extend(d.push(&stream[at..at + n]).unwrap());
            at += n;
        }
        assert_eq!(got, messages, "DATA frame boundaries are irrelevant");
        assert_eq!(d.finish(), Ok(()));
    }
    let mut d = Deframer::default();
    assert_eq!(d.push(&[0, 0xff, 0, 0, 0]), Err(Code::ResourceExhausted));
    assert_eq!(
        Deframer::default().push(&[1, 0, 0, 0, 0]),
        Err(Code::Internal)
    );
    let mut d = Deframer::default();
    assert!(d.push(&frame_message(b"abc")[..6]).unwrap().is_empty());
    assert_eq!(d.finish(), Err(Code::Internal));

    assert_eq!(parse_timeout("1S"), Some(1_000_000_000));
    assert_eq!(encode_timeout(250_000_000), "250000u");
    for bad in ["", "S", "123456789S", "-1S", "1s", "1.5S", "1é"] {
        assert_eq!(parse_timeout(bad), None, "{bad:?}");
    }
    for _ in 0..5000 {
        let ns = r.next() >> r.below(60).max(10);
        let text = encode_timeout(ns);
        let back = parse_timeout(&text).unwrap();
        assert!(text.len() <= 9 && back >= ns, "{ns} -> {text}");
        // a coarser unit is used only when the finer one needs more than 8 digits, so one unit is at most 1000 x ns / 1e8
        assert!(
            back - ns <= ns / 100_000,
            "rounding error below one unit: {ns} -> {text}"
        );
        let message: String = (0..r.below(12))
            .map(|_| ['a', ' ', '%', '\n', 'é', '€', '4', '1'][r.below(8) as usize])
            .collect();
        let encoded = percent_encode(&message);
        assert!(encoded.bytes().all(|b| (0x20..=0x7e).contains(&b)));
        assert_eq!(percent_decode(&encoded), message);
    }
    "  2000 random chunkings reassembled exactly; grpc-timeout and grpc-message encodings round-trip"
        .to_string()
}

pub fn streaming_test() -> String {
    let mut r = Rng(4);
    for run in 0..600 {
        let mode = [
            Mode::Unary,
            Mode::ServerStreaming,
            Mode::ClientStreaming,
            Mode::Bidi,
        ][run % 4];
        let count = if matches!(mode, Mode::Unary | Mode::ServerStreaming) {
            1
        } else {
            r.below(8)
        };
        let requests: Vec<Vec<u8>> = (0..count)
            .map(|_| {
                (0..r.below(200))
                    .map(|_| b'a' + r.below(26) as u8)
                    .collect()
            })
            .collect();
        let result = call(mode, &requests, 1 + r.below(10), "1H", None, run as u64);
        assert_eq!(result.status, Code::Ok as u32, "{mode:?} run {run}");
        let upper: Vec<Vec<u8>> = requests.iter().map(|m| m.to_ascii_uppercase()).collect();
        match mode {
            Mode::Unary | Mode::Bidi => assert_eq!(result.responses, upper),
            Mode::ClientStreaming => assert_eq!(result.responses, [upper.concat()]),
            Mode::ServerStreaming => assert_eq!(result.responses.concat(), upper.concat()),
        }
    }
    let failed = call(
        Mode::Bidi,
        &[b"ok".to_vec(), b"!no".to_vec(), b"never".to_vec()],
        1,
        "1H",
        None,
        9,
    );
    assert_eq!(
        (failed.status, failed.message.as_str()),
        (Code::InvalidArgument as u32, "bad input: ‘!’ 100%")
    );
    assert_eq!(
        (failed.responses, failed.server_handled),
        (vec![b"OK".to_vec()], 2),
        "earlier responses arrive, later requests are not handled"
    );

    let big: Vec<Vec<u8>> = vec![vec![b'x'; 40]; 100];
    let fast = call(Mode::Bidi, &big, 1, "1H", None, 1);
    let slow = call(Mode::Bidi, &big, 50, "1H", None, 1);
    assert!(slow.status == 0 && slow.ticks > 3 * fast.ticks);
    assert!(
        slow.max_buffered <= 2 * WINDOW + 45,
        "a slow reader bounds memory: {} bytes of 4500",
        slow.max_buffered
    );
    let timed_out = call(Mode::Bidi, &big, 50, "500m", None, 1);
    assert_eq!(timed_out.status, Code::DeadlineExceeded as u32);
    assert!(
        timed_out.server_saw_cancel
            && timed_out.server_handled < 100
            && timed_out.responses.len() < 100
    );
    let cancelled = call(Mode::Bidi, &big, 1, "1H", Some(100), 1);
    assert_eq!(cancelled.status, Code::Cancelled as u32);
    assert!(
        cancelled.server_saw_cancel && cancelled.server_handled < 100 && cancelled.ticks >= 100
    );
    format!(
        "  600 calls across 4 streaming modes correct; slow reader held at most {} bytes of 4500; trailers, deadline and cancel observed",
        slow.max_buffered
    )
}
