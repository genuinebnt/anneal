//! Raw declarations of the Linux calls this crate uses. All of them are in the C library that `std` already links.

use std::os::raw::{c_int, c_long, c_void};

extern "C" {
    pub fn syscall(number: c_long, ...) -> c_long;
    pub fn epoll_create1(flags: c_int) -> c_int;
    pub fn epoll_ctl(epfd: c_int, op: c_int, fd: c_int, event: *mut EpollEvent) -> c_int;
    pub fn epoll_wait(epfd: c_int, events: *mut EpollEvent, maxevents: c_int, timeout: c_int) -> c_int;
    pub fn close(fd: c_int) -> c_int;
    pub fn sendfile(out_fd: c_int, in_fd: c_int, offset: *mut i64, count: usize) -> isize;
    pub fn mmap(addr: *mut c_void, len: usize, prot: c_int, flags: c_int, fd: c_int, offset: i64) -> *mut c_void;
    pub fn munmap(addr: *mut c_void, len: usize) -> c_int;
}

pub const EPOLL_CTL_ADD: c_int = 1;
pub const EPOLLIN: u32 = 1;
pub const PROT_READ: c_int = 1;
pub const PROT_WRITE: c_int = 2;
pub const MAP_SHARED: c_int = 1;
pub const MAP_POPULATE: c_int = 0x8000;
pub const MAP_FAILED: *mut c_void = !0 as *mut c_void;

/// `struct epoll_event` is packed on x86-64 and naturally aligned elsewhere.
#[cfg_attr(target_arch = "x86_64", repr(C, packed))]
#[cfg_attr(not(target_arch = "x86_64"), repr(C))]
#[derive(Clone, Copy)]
pub struct EpollEvent {
    pub events: u32,
    pub data: u64,
}

#[cfg(target_arch = "x86_64")]
pub const SYS_GETPPID: c_long = 110;
#[cfg(target_arch = "aarch64")]
pub const SYS_GETPPID: c_long = 173;
pub const SYS_IO_URING_SETUP: c_long = 425;
pub const SYS_IO_URING_ENTER: c_long = 426;

/// The cheapest real system call there is: it reads one field and returns.
pub fn getppid() -> i64 {
    // SAFETY: getppid takes no arguments and has no side effects.
    unsafe { syscall(SYS_GETPPID) as i64 }
}
