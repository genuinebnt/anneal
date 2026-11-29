//! A gRPC call over a model of one HTTP/2 stream: frames are enum values on in-memory queues, with one flow-control
//! window per direction (no HPACK, no connection window, no TLS). It covers the four call modes, backpressure from a
//! slow reader, trailers, the deadline and cancellation.

use std::collections::VecDeque;

use crate::Rng;
use crate::grpc::{Code, Deframer, frame_message, parse_timeout, percent_decode, percent_encode};

#[derive(Debug, Clone, PartialEq)]
enum H2 {
    Data(Vec<u8>),
    EndStream,             // client half-close
    Trailers(u32, String), // grpc-status and percent-encoded grpc-message; ends the response
    RstStreamCancel,
}
pub(crate) const WINDOW: usize = 64;
const MAX_FRAME: usize = 24;
/// One direction of a stream. `credit` is what the SENDER may still put on the wire.
struct Half {
    wire: VecDeque<H2>,
    credit: usize,
    outbox: VecDeque<u8>,   // framed bytes waiting for credit
    last_frame: Option<H2>, // sent once the outbox has drained
    deframer: Deframer,
    unread: VecDeque<Vec<u8>>, // complete messages the application has not consumed
    unacked: usize,            // bytes received and not yet returned as window
    updates: VecDeque<usize>,  // WINDOW_UPDATE frames travelling back to the sender
}
impl Half {
    fn new() -> Self {
        Half {
            wire: VecDeque::new(),
            credit: WINDOW,
            outbox: VecDeque::new(),
            last_frame: None,
            deframer: Deframer::default(),
            unread: VecDeque::new(),
            unacked: 0,
            updates: VecDeque::new(),
        }
    }
    fn send(&mut self, message: &[u8]) {
        self.outbox.extend(frame_message(message));
    }
    fn flush(&mut self) {
        while self.credit > 0 && !self.outbox.is_empty() {
            let n = self.outbox.len().min(self.credit).min(MAX_FRAME);
            self.credit -= n;
            self.wire
                .push_back(H2::Data(self.outbox.drain(..n).collect()));
        }
        if self.outbox.is_empty()
            && let Some(frame) = self.last_frame.take()
        {
            self.wire.push_back(frame); // HEADERS/trailers are not flow controlled
        }
    }
    fn receive_data(&mut self, bytes: &[u8]) {
        self.unacked += bytes.len();
        let messages = self
            .deframer
            .push(bytes)
            .expect("our peer frames correctly");
        self.unread.extend(messages);
    }
    /// Return window only while the application keeps up: that is the backpressure. (A PARTIAL message is acknowledged
    /// at once, otherwise a message larger than the window could never complete: deadlock.)
    fn replenish(&mut self) {
        if self.unread.is_empty() && self.unacked > 0 {
            self.updates.push_back(std::mem::take(&mut self.unacked));
        }
    }
    /// Conservation law: every byte of window is exactly one of: unspent, on the wire, held by the receiver, or on its way back.
    fn check_window(&self) {
        let in_flight: usize = self
            .wire
            .iter()
            .map(|f| if let H2::Data(d) = f { d.len() } else { 0 })
            .sum();
        assert_eq!(
            self.credit + in_flight + self.unacked + self.updates.iter().sum::<usize>(),
            WINDOW
        );
    }
}
#[derive(Debug, PartialEq, Clone, Copy)]
pub(crate) enum Mode {
    Unary,
    ServerStreaming,
    ClientStreaming,
    Bidi,
}
#[derive(Debug)]
pub(crate) struct CallResult {
    pub(crate) status: u32,
    pub(crate) message: String,
    pub(crate) responses: Vec<Vec<u8>>,
    pub(crate) server_handled: usize,
    pub(crate) server_saw_cancel: bool,
    pub(crate) max_buffered: usize,
    pub(crate) ticks: u64,
}
/// The service upper-cases bytes; a request starting with '!' is rejected with a non-ASCII error text.
/// `timeout` is the `grpc-timeout` header value; one tick stands for one millisecond.
pub(crate) fn call(
    mode: Mode,
    requests: &[Vec<u8>],
    client_reads_every: u64,
    timeout: &str,
    cancel_at: Option<u64>,
    seed: u64,
) -> CallResult {
    let (mut up, mut down) = (Half::new(), Half::new());
    let mut r = Rng(seed);
    requests.iter().for_each(|m| up.send(m));
    up.last_frame = Some(H2::EndStream);
    let deadline = parse_timeout(timeout).expect("valid grpc-timeout") / 1_000_000;
    let mut out = CallResult {
        status: Code::Ok as u32,
        message: String::new(),
        responses: vec![],
        server_handled: 0,
        server_saw_cancel: false,
        max_buffered: 0,
        ticks: 0,
    };
    let (mut collected, mut server_saw_end, mut server_done, mut finished, mut abandoned) =
        (vec![], false, false, false, None);
    for tick in 0u64.. {
        out.ticks = tick;
        if abandoned.is_none() && (tick >= deadline || cancel_at == Some(tick)) {
            // the client gives up: both cases are an RST_STREAM on the wire, with different local status
            abandoned = Some(if tick >= deadline {
                Code::DeadlineExceeded
            } else {
                Code::Cancelled
            });
            up.outbox.clear();
            up.last_frame = None;
            up.wire.push_back(H2::RstStreamCancel);
        }
        up.flush();
        down.flush();
        // the network delivers a random number of frames in each direction, in order
        for _ in 0..r.below(3) {
            match up.wire.pop_front() {
                None => break,
                Some(H2::Data(bytes)) => up.receive_data(&bytes),
                Some(H2::EndStream) => {
                    up.deframer.finish().expect("no truncated request");
                    server_saw_end = true;
                }
                Some(H2::RstStreamCancel) => {
                    out.server_saw_cancel = true;
                    server_done = true;
                }
                Some(other) => panic!("unexpected upstream frame {other:?}"),
            }
        }
        if out.server_saw_cancel {
            out.status = abandoned.expect("only the client cancels") as u32;
            return out;
        }
        // server application: handle one request only when its own output is not backed up
        if !server_done && down.outbox.is_empty() {
            if let Some(m) = up.unread.pop_front() {
                out.server_handled += 1;
                let reply = m.to_ascii_uppercase();
                if m.first() == Some(&b'!') {
                    down.last_frame = Some(H2::Trailers(
                        Code::InvalidArgument as u32,
                        percent_encode("bad input: ‘!’ 100%"),
                    ));
                    server_done = true;
                } else {
                    match mode {
                        Mode::Unary | Mode::Bidi => down.send(&reply),
                        Mode::ServerStreaming => reply.chunks(8).for_each(|c| down.send(c)),
                        Mode::ClientStreaming => collected.extend(reply),
                    }
                }
            } else if server_saw_end {
                if mode == Mode::ClientStreaming {
                    down.send(&collected);
                }
                down.last_frame = Some(H2::Trailers(Code::Ok as u32, String::new()));
                server_done = true;
            }
        }
        for _ in 0..r.below(3) {
            match down.wire.pop_front() {
                None => break,
                Some(H2::Data(bytes)) => down.receive_data(&bytes),
                Some(H2::Trailers(code, text)) => {
                    down.deframer.finish().expect("no truncated response");
                    out.status = code;
                    out.message = percent_decode(&text);
                    finished = true;
                }
                Some(other) => panic!("unexpected downstream frame {other:?}"),
            }
        }
        let buffered =
            down.unread.iter().map(|m| m.len() + 5).sum::<usize>() + down.deframer.buffer.len();
        out.max_buffered = out.max_buffered.max(buffered);
        // client application, possibly slow
        if abandoned.is_none() && tick % client_reads_every == 0 {
            out.responses.extend(down.unread.pop_front());
        }
        for half in [&mut up, &mut down] {
            half.replenish();
            if r.below(2) == 0 {
                half.credit += half.updates.pop_front().unwrap_or(0);
            }
            half.check_window();
        }
        if finished && down.unread.is_empty() && abandoned.is_none() {
            return out;
        }
        assert!(
            tick < 1_000_000,
            "the stream stalled: flow-control deadlock"
        );
    }
    unreachable!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_unary_call_gets_one_answer_and_an_ok_status() {
        let r = call(Mode::Unary, &[b"abc".to_vec()], 1, "1S", None, 1);
        assert_eq!(
            (r.status, r.responses),
            (Code::Ok as u32, vec![b"ABC".to_vec()])
        );
    }

    #[test]
    fn the_sender_never_spends_more_than_the_window() {
        let mut h = Half::new();
        h.send(&[7; 200]);
        h.flush();
        let sent: usize = h
            .wire
            .iter()
            .map(|f| if let H2::Data(d) = f { d.len() } else { 0 })
            .sum();
        assert_eq!(
            (sent, h.credit),
            (WINDOW, 0),
            "the rest waits in the outbox for a WINDOW_UPDATE"
        );
        assert!(
            h.wire
                .iter()
                .all(|f| matches!(f, H2::Data(d) if d.len() <= MAX_FRAME))
        );
        h.check_window();
    }
}
