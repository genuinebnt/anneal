//! The few socket calls std does not offer, through libc (Unix only): set and get an int socket option, bind a UDP
//! socket with SO_REUSEADDR or SO_REUSEPORT set BEFORE bind, and listen with an explicit backlog.

use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener, UdpSocket};
use std::os::fd::{AsRawFd, FromRawFd, RawFd};
pub(crate) fn set_int(fd: RawFd, level: i32, name: i32, val: i32) -> io::Result<()> {
    // SAFETY: `val` outlives the call and the length passed is exactly size_of::<c_int>().
    let r = unsafe {
        libc::setsockopt(
            fd,
            level,
            name,
            &val as *const i32 as *const libc::c_void,
            size_of::<i32>() as libc::socklen_t,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

pub(crate) fn get_int(fd: RawFd, level: i32, name: i32) -> io::Result<i32> {
    let mut val: i32 = 0;
    let mut len = size_of::<i32>() as libc::socklen_t;
    // SAFETY: `val` and `len` are valid, writable and correctly sized for an int-valued option.
    let r = unsafe {
        libc::getsockopt(
            fd,
            level,
            name,
            &mut val as *mut i32 as *mut libc::c_void,
            &mut len,
        )
    };
    if r == 0 {
        Ok(val)
    } else {
        Err(io::Error::last_os_error())
    }
}

fn sockaddr(addr: SocketAddrV4) -> libc::sockaddr_in {
    // SAFETY: sockaddr_in is plain old data; all-zero is a valid value (we then fill the used fields).
    let mut sa: libc::sockaddr_in = unsafe { std::mem::zeroed() };
    sa.sin_family = libc::AF_INET as libc::sa_family_t;
    sa.sin_port = addr.port().to_be();
    sa.sin_addr = libc::in_addr {
        s_addr: u32::from(*addr.ip()).to_be(),
    };
    sa
}

fn bind_fd(fd: RawFd, addr: SocketAddrV4) -> io::Result<()> {
    let sa = sockaddr(addr);
    // SAFETY: `sa` is a valid sockaddr_in and the length matches its type.
    let r = unsafe {
        libc::bind(
            fd,
            &sa as *const _ as *const libc::sockaddr,
            size_of::<libc::sockaddr_in>() as libc::socklen_t,
        )
    };
    if r == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Create a UDP socket, apply SO_REUSEADDR / SO_REUSEPORT BEFORE bind (options only matter then), bind.
pub(crate) fn udp_bind(
    addr: SocketAddrV4,
    reuse_addr: bool,
    reuse_port: bool,
) -> io::Result<UdpSocket> {
    // SAFETY: plain socket(2) call; the result is checked.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_DGRAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `fd` is a freshly created descriptor that nothing else owns; UdpSocket now closes it on drop.
    let s = unsafe { UdpSocket::from_raw_fd(fd) };
    if reuse_addr {
        set_int(fd, libc::SOL_SOCKET, libc::SO_REUSEADDR, 1)?;
    }
    if reuse_port {
        set_int(fd, libc::SOL_SOCKET, libc::SO_REUSEPORT, 1)?;
    }
    bind_fd(fd, addr)?;
    Ok(s)
}

/// A TCP listener with an explicit listen(2) backlog (std always uses its own default).
pub(crate) fn tcp_listen(backlog: i32) -> io::Result<TcpListener> {
    // SAFETY: plain socket(2) call; the result is checked.
    let fd = unsafe { libc::socket(libc::AF_INET, libc::SOCK_STREAM, 0) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: freshly created, exclusively owned descriptor; TcpListener closes it on drop.
    let l = unsafe { TcpListener::from_raw_fd(fd) };
    bind_fd(fd, SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))?;
    // SAFETY: valid bound stream socket.
    if unsafe { libc::listen(fd, backlog) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(l)
}

pub(crate) fn fd_of<T: AsRawFd>(t: &T) -> RawFd {
    t.as_raw_fd()
}
