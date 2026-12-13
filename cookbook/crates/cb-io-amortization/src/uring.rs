//! A minimal `io_uring`, written against the kernel's structures.
//!
//! `io_uring` is two rings in memory shared with the kernel. The **submission queue** (SQ) holds requests the program writes;
//! the **completion queue** (CQ) holds results the kernel writes. The program fills any number of submission entries, bumps the
//! SQ tail once, and calls `io_uring_enter` once to tell the kernel; the kernel does the work and posts a completion for each.
//! One system call can start and finish hundreds of operations, so the toll of the call is shared.
//!
//! Everything here is a handful of structures and three system calls (`setup`, `enter`, and `mmap` for the rings). The ordering
//! matters: the program writes entries and then publishes the tail with `Release`; it reads the completion tail with `Acquire`
//! before it reads the entries, and publishes the new completion head with `Release` once it has read them.
//!
//! Only `NOP` and `READ` are wrapped. The oracle for reads is a plain `pread` of the same range.

use crate::sys::*;
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicU32, Ordering};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct SqOffsets {
    head: u32,
    tail: u32,
    ring_mask: u32,
    ring_entries: u32,
    flags: u32,
    dropped: u32,
    array: u32,
    resv1: u32,
    user_addr: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CqOffsets {
    head: u32,
    tail: u32,
    ring_mask: u32,
    ring_entries: u32,
    overflow: u32,
    cqes: u32,
    flags: u32,
    resv1: u32,
    user_addr: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Params {
    sq_entries: u32,
    cq_entries: u32,
    flags: u32,
    sq_thread_cpu: u32,
    sq_thread_idle: u32,
    features: u32,
    wq_fd: u32,
    resv: [u32; 3],
    sq_off: SqOffsets,
    cq_off: CqOffsets,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Sqe {
    opcode: u8,
    flags: u8,
    ioprio: u16,
    fd: i32,
    off: u64,
    addr: u64,
    len: u32,
    op_flags: u32,
    user_data: u64,
    buf_index: u16,
    personality: u16,
    splice_fd_in: i32,
    addr3: u64,
    pad: u64,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct Cqe {
    pub user_data: u64,
    pub res: i32,
    pub flags: u32,
}

const OP_NOP: u8 = 0;
const OP_READ: u8 = 22;
const ENTER_GETEVENTS: u32 = 1;
const OFF_SQ_RING: i64 = 0;
const OFF_CQ_RING: i64 = 0x8000000;
const OFF_SQES: i64 = 0x10000000;
const FEAT_SINGLE_MMAP: u32 = 1;

const _: () = assert!(std::mem::size_of::<Sqe>() == 64);
const _: () = assert!(std::mem::size_of::<Cqe>() == 16);
const _: () = assert!(std::mem::size_of::<Params>() == 120);

pub struct Ring {
    fd: i32,
    sq_ptr: *mut u8,
    sq_len: usize,
    cq_ptr: *mut u8,
    cq_len: usize,
    sqes: *mut Sqe,
    sqes_len: usize,
    p: Params,
    /// The tail the program has written but not yet published to the kernel.
    local_tail: u32,
    /// `io_uring_enter` calls made.
    pub enters: u64,
}

// SAFETY: the ring's memory is only touched through `&mut self`, so moving it between threads is fine.
unsafe impl Send for Ring {}

fn map(fd: i32, len: usize, off: i64) -> Result<*mut u8, String> {
    // SAFETY: mapping a range of the ring fd with the offsets and lengths the kernel gave.
    let p = unsafe { mmap(std::ptr::null_mut(), len, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_POPULATE, fd, off) };
    if p == MAP_FAILED {
        Err(format!("mmap failed: {}", std::io::Error::last_os_error()))
    } else {
        Ok(p as *mut u8)
    }
}

impl Ring {
    /// Creates a ring with room for `entries` submissions. `Err` if the kernel refuses (old kernel, or blocked by policy).
    pub fn new(entries: u32) -> Result<Ring, String> {
        let mut p = Params::default();
        // SAFETY: `p` is a valid, zeroed `io_uring_params` the kernel fills in.
        let fd = unsafe { syscall(SYS_IO_URING_SETUP, entries as i64, &mut p as *mut Params) };
        if fd < 0 {
            return Err(format!("io_uring_setup failed: {}", std::io::Error::last_os_error()));
        }
        let fd = fd as i32;
        let sq_len = p.sq_off.array as usize + p.sq_entries as usize * 4;
        let cq_len = p.cq_off.cqes as usize + p.cq_entries as usize * std::mem::size_of::<Cqe>();
        let single = p.features & FEAT_SINGLE_MMAP != 0;
        let sq_map = sq_len.max(if single { cq_len } else { 0 });
        let sq_ptr = map(fd, sq_map, OFF_SQ_RING)?;
        let cq_ptr = if single { sq_ptr } else { map(fd, cq_len, OFF_CQ_RING)? };
        let sqes_len = p.sq_entries as usize * std::mem::size_of::<Sqe>();
        let sqes = map(fd, sqes_len, OFF_SQES)? as *mut Sqe;
        let local_tail = 0;
        let mut r = Ring { fd, sq_ptr, sq_len: sq_map, cq_ptr, cq_len, sqes, sqes_len, p, local_tail, enters: 0 };
        r.local_tail = r.sq_tail().load(Ordering::Relaxed);
        Ok(r)
    }

    fn sq_head(&self) -> &AtomicU32 {
        // SAFETY: the offset came from the kernel and points at a u32 inside the mapped ring.
        unsafe { &*(self.sq_ptr.add(self.p.sq_off.head as usize) as *const AtomicU32) }
    }
    fn sq_tail(&self) -> &AtomicU32 {
        // SAFETY: as above.
        unsafe { &*(self.sq_ptr.add(self.p.sq_off.tail as usize) as *const AtomicU32) }
    }
    fn cq_head(&self) -> &AtomicU32 {
        // SAFETY: as above.
        unsafe { &*(self.cq_ptr.add(self.p.cq_off.head as usize) as *const AtomicU32) }
    }
    fn cq_tail(&self) -> &AtomicU32 {
        // SAFETY: as above.
        unsafe { &*(self.cq_ptr.add(self.p.cq_off.tail as usize) as *const AtomicU32) }
    }

    pub fn capacity(&self) -> u32 {
        self.p.sq_entries
    }

    /// Entries written and not yet submitted.
    pub fn pending(&self) -> u32 {
        self.local_tail.wrapping_sub(self.sq_tail().load(Ordering::Relaxed))
    }

    fn push(&mut self, sqe: Sqe) -> Result<(), &'static str> {
        let head = self.sq_head().load(Ordering::Acquire);
        if self.local_tail.wrapping_sub(head) >= self.p.sq_entries {
            return Err("submission queue full");
        }
        let mask = self.p.sq_entries - 1;
        let idx = self.local_tail & mask;
        // SAFETY: `idx` is below `sq_entries`, so it is inside the mapped entry array and the index array.
        unsafe {
            self.sqes.add(idx as usize).write(sqe);
            (self.sq_ptr.add(self.p.sq_off.array as usize) as *mut u32).add(idx as usize).write(idx);
        }
        self.local_tail = self.local_tail.wrapping_add(1);
        Ok(())
    }

    pub fn push_nop(&mut self, user_data: u64) -> Result<(), &'static str> {
        self.push(Sqe { opcode: OP_NOP, user_data, ..Sqe::default() })
    }

    /// Reads `len` bytes at `offset` of `fd` into `buf`. The buffer must stay alive and unmoved until the completion arrives.
    pub fn push_read(&mut self, fd: &impl AsRawFd, buf: *mut u8, len: u32, offset: u64, user_data: u64) -> Result<(), &'static str> {
        self.push(Sqe { opcode: OP_READ, fd: fd.as_raw_fd(), off: offset, addr: buf as u64, len, user_data, ..Sqe::default() })
    }

    /// Publishes every pushed entry with one call, and waits until `wait` completions are available.
    pub fn submit_and_wait(&mut self, wait: u32) -> Result<u32, String> {
        let n = self.pending();
        self.sq_tail().store(self.local_tail, Ordering::Release);
        let flags = if wait > 0 { ENTER_GETEVENTS } else { 0 };
        // SAFETY: `fd` is the ring; a null signal set with size 0 means no mask.
        let r = unsafe { syscall(SYS_IO_URING_ENTER, self.fd as i64, n as i64, wait as i64, flags as i64, std::ptr::null::<u8>(), 0i64) };
        self.enters += 1;
        if r < 0 {
            return Err(format!("io_uring_enter: {}", std::io::Error::last_os_error()));
        }
        Ok(r as u32)
    }

    /// Takes the next completion, if there is one.
    pub fn pop(&mut self) -> Option<Cqe> {
        let head = self.cq_head().load(Ordering::Relaxed);
        if head == self.cq_tail().load(Ordering::Acquire) {
            return None;
        }
        let idx = head & (self.p.cq_entries - 1);
        // SAFETY: `idx` is inside the completion array, and the Acquire load above made the kernel's write visible.
        let cqe = unsafe { *((self.cq_ptr.add(self.p.cq_off.cqes as usize) as *const Cqe).add(idx as usize)) };
        self.cq_head().store(head.wrapping_add(1), Ordering::Release);
        Some(cqe)
    }
}

impl Drop for Ring {
    fn drop(&mut self) {
        // SAFETY: unmapping and closing what `new` mapped and opened, once.
        unsafe {
            munmap(self.sqes as *mut _, self.sqes_len);
            if self.cq_ptr != self.sq_ptr {
                munmap(self.cq_ptr as *mut _, self.cq_len);
            }
            munmap(self.sq_ptr as *mut _, self.sq_len);
            close(self.fd);
        }
    }
}

/// Runs `total` no-op requests in batches of `batch`, one `enter` per batch. Returns (completions seen, enter calls).
pub fn run_nops(ring: &mut Ring, total: u64, batch: u32) -> Result<(u64, u64), String> {
    let (mut sent, mut done) = (0u64, 0u64);
    let before = ring.enters;
    while sent < total {
        let n = (batch as u64).min(total - sent) as u32;
        for k in 0..n {
            ring.push_nop(sent + k as u64).map_err(|e| e.to_string())?;
        }
        ring.submit_and_wait(n)?;
        while let Some(c) = ring.pop() {
            assert!(c.res == 0);
            done += 1;
        }
        sent += n as u64;
    }
    Ok((done, ring.enters - before))
}

/// Reads `count` blocks of `block` bytes, `batch` at a time, at offsets `i * block % file_len`, and returns the sum of every
/// byte read, which the caller compares with a `pread` of the same blocks.
pub fn read_blocks(ring: &mut Ring, file: &std::fs::File, file_len: u64, block: usize, count: u64, batch: u32) -> Result<(u64, u64), String> {
    let mut bufs = vec![0u8; block * batch as usize];
    let (mut sum, mut i) = (0u64, 0u64);
    let before = ring.enters;
    while i < count {
        let n = (batch as u64).min(count - i) as u32;
        for k in 0..n {
            let off = ((i + k as u64) * block as u64) % (file_len - block as u64 + 1);
            let p = bufs[k as usize * block..].as_mut_ptr();
            ring.push_read(file, p, block as u32, off, k as u64).map_err(|e| e.to_string())?;
        }
        ring.submit_and_wait(n)?;
        let mut got = 0;
        while let Some(c) = ring.pop() {
            if c.res != block as i32 {
                return Err(format!("short or failed read: {}", c.res));
            }
            got += 1;
        }
        assert_eq!(got, n);
        sum += bufs[..n as usize * block].iter().map(|&b| b as u64).sum::<u64>();
        i += n as u64;
    }
    Ok((sum, ring.enters - before))
}

/// The same reads with one `pread` each.
pub fn pread_blocks(file: &std::fs::File, file_len: u64, block: usize, count: u64) -> u64 {
    use std::os::unix::fs::FileExt;
    let mut buf = vec![0u8; block];
    let mut sum = 0u64;
    for i in 0..count {
        let off = (i * block as u64) % (file_len - block as u64 + 1);
        file.read_exact_at(&mut buf, off).unwrap();
        sum += buf.iter().map(|&b| b as u64).sum::<u64>();
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(n: u32) -> Option<Ring> {
        match Ring::new(n) {
            Ok(r) => Some(r),
            Err(e) => {
                eprintln!("io_uring unavailable here: {e}");
                None
            }
        }
    }

    #[test]
    fn nops_complete_and_the_call_count_is_total_over_batch() {
        let Some(mut r) = ring(64) else { return };
        for batch in [1u32, 8, 64] {
            let (done, enters) = run_nops(&mut r, 6400, batch).unwrap();
            assert_eq!(done, 6400);
            assert_eq!(enters, 6400 / batch as u64, "batch {batch}");
        }
    }

    #[test]
    fn reads_through_the_ring_match_pread() {
        let Some(mut r) = ring(32) else { return };
        let p = std::env::temp_dir().join(format!("cb-uring-{}", std::process::id()));
        crate::copy::make_source(&p, 1 << 20).unwrap();
        let f = std::fs::File::open(&p).unwrap();
        let want = pread_blocks(&f, 1 << 20, 4096, 500);
        for batch in [1u32, 7, 32] {
            let (got, enters) = read_blocks(&mut r, &f, 1 << 20, 4096, 500, batch).unwrap();
            assert_eq!(got, want, "batch {batch}");
            assert_eq!(enters, 500u64.div_ceil(batch as u64));
        }
        std::fs::remove_file(p).ok();
    }

    #[test]
    fn the_submission_queue_refuses_more_than_it_holds() {
        let Some(mut r) = ring(4) else { return };
        let cap = r.capacity();
        for i in 0..cap {
            r.push_nop(i as u64).unwrap();
        }
        assert!(r.push_nop(99).is_err());
        r.submit_and_wait(cap).unwrap();
        while r.pop().is_some() {}
        assert!(r.push_nop(100).is_ok());
    }
}
