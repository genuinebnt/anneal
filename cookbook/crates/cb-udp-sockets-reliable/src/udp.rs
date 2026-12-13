//! Part 1's helpers: a UDP socket on loopback with read and write timeouts, and how to tell a timeout from an error.

use std::io::{self, ErrorKind};
use std::net::UdpSocket;
use std::time::Duration;

pub(crate) const TMO: Duration = Duration::from_millis(500);

pub fn udp_local() -> UdpSocket {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.set_read_timeout(Some(TMO)).unwrap();
    s.set_write_timeout(Some(TMO)).unwrap();
    s
}

pub fn is_timeout(e: &io::Error) -> bool {
    matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}
