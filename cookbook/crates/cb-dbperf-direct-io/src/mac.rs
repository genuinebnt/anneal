//! The nearest macOS has to direct I/O, and to a completion queue.
//!
//! - `F_NOCACHE` turns caching off for a file descriptor. It is a request, not the `O_DIRECT` contract: a misaligned read is
//!   served (through a kernel copy) where `O_DIRECT` refuses it, and data already cached may still be served from memory.
//! - `kqueue` cannot say when a read of a regular file has finished: for a file, `EVFILT_READ` means "the position is not at
//!   the end", which is true before any I/O. What does complete through a `kqueue` is POSIX `aio_read` with `SIGEV_KEVENT`
//!   (`EVFILT_AIO`), which is what `Ring` drives. The kernel reaps the request when it delivers that event, so the result has
//!   to be read from the event itself, with `kevent64`: calling `aio_return` afterwards fails.
//! - `fsync` hands the data to the drive and stops there. `F_FULLFSYNC` asks the drive to flush its own cache too, and it is
//!   what Rust's `File::sync_data` and `sync_all` call on Apple targets. `F_BARRIERFSYNC` only orders the drive's writes.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

pub use crate::buf::*;

/// `SIGEV_KEVENT` from `<sys/signal.h>`: notify by posting to the kqueue whose descriptor is in `sigev_signo`.
const SIGEV_KEVENT: libc::c_int = 4;

fn check(ret: libc::c_int) -> io::Result<libc::c_int> {
    if ret == -1 { Err(io::Error::last_os_error()) } else { Ok(ret) }
}

/// Turn the cache off for this descriptor.
pub fn no_cache(f: &File) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor we own, with the integer argument F_NOCACHE takes.
    check(unsafe { libc::fcntl(f.as_raw_fd(), libc::F_NOCACHE, 1) }).map(drop)
}

pub fn open_uncached_read(p: &Path) -> io::Result<File> {
    let f = File::open(p)?;
    no_cache(&f)?;
    Ok(f)
}

/// `dsync` adds `O_DSYNC`, which on macOS waits for the drive to have the data but not for its cache to reach the media.
pub fn open_uncached_write(p: &Path, dsync: bool) -> io::Result<File> {
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).custom_flags(if dsync { libc::O_DSYNC } else { 0 }).open(p)?;
    no_cache(&f)?;
    Ok(f)
}

/// Plain `fsync(2)`: not what `File::sync_all` does on macOS.
pub fn plain_fsync(f: &File) -> io::Result<()> {
    // SAFETY: fsync on a descriptor we own.
    check(unsafe { libc::fsync(f.as_raw_fd()) }).map(drop)
}

/// `F_BARRIERFSYNC`: the writes before it reach the media before the writes after it. It does not wait for the media.
pub fn barrier_fsync(f: &File) -> io::Result<()> {
    // SAFETY: fcntl on a descriptor we own; the command takes no pointer.
    check(unsafe { libc::fcntl(f.as_raw_fd(), libc::F_BARRIERFSYNC) }).map(drop)
}

/// A test file written with the cache off, so that the first read of it comes from the drive.
pub fn make_file_uncached(p: &Path, bytes: u64) -> io::Result<()> {
    use std::os::unix::fs::FileExt;
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(true).open(p)?;
    no_cache(&f)?;
    let mut buf = AlignedBuf::new(1 << 20);
    let mut off = 0;
    while off < bytes {
        let n = (bytes - off).min(buf.len() as u64) as usize;
        fill_pattern(&mut buf.as_mut_slice()[..n], off);
        f.write_all_at(&buf.as_slice()[..n], off)?;
        off += n as u64;
    }
    f.sync_all()
}

/// A read-only shared mapping of a whole file, unmapped on drop.
struct Mapping {
    ptr: *mut libc::c_void,
    len: usize,
}

impl Mapping {
    fn new(f: &File) -> io::Result<Mapping> {
        let len = f.metadata()?.len() as usize;
        // SAFETY: a new mapping of `len` bytes of a file we hold open; the kernel chooses the address.
        let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, f.as_raw_fd(), 0) };
        if ptr == libc::MAP_FAILED { Err(io::Error::last_os_error()) } else { Ok(Mapping { ptr, len }) }
    }
}

impl Drop for Mapping {
    fn drop(&mut self) {
        // SAFETY: the mapping made in `new`, unmapped once.
        unsafe { libc::munmap(self.ptr, self.len) };
    }
}

/// Drop a file's pages from the unified buffer cache without root (`purge` needs it): `msync(MS_INVALIDATE)` on a mapping.
pub fn evict(p: &Path) -> io::Result<()> {
    let m = Mapping::new(&File::open(p)?)?;
    // SAFETY: the whole mapping, which is never accessed through this pointer.
    check(unsafe { libc::msync(m.ptr, m.len, libc::MS_INVALIDATE) }).map(drop)
}

/// The number of the file's pages that are in memory now, and the number of pages it has.
pub fn resident_pages(p: &Path) -> io::Result<(usize, usize)> {
    let m = Mapping::new(&File::open(p)?)?;
    // SAFETY: sysconf has no preconditions.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    let mut vec = vec![0u8; m.len.div_ceil(page)];
    // SAFETY: `vec` has one byte for each page of the mapping, which is what mincore writes.
    check(unsafe { libc::mincore(m.ptr, m.len, vec.as_mut_ptr().cast()) })?;
    Ok((vec.iter().filter(|&&b| b as libc::c_int & libc::MINCORE_INCORE != 0).count(), vec.len()))
}

/// A kqueue descriptor, closed on drop.
struct Kqueue(libc::c_int);

impl Kqueue {
    fn new() -> io::Result<Kqueue> {
        // SAFETY: kqueue takes no arguments.
        check(unsafe { libc::kqueue() }).map(Kqueue)
    }
}

impl Drop for Kqueue {
    fn drop(&mut self) {
        // SAFETY: a descriptor this value owns, closed once.
        unsafe { libc::close(self.0) };
    }
}

fn empty_event() -> libc::kevent {
    // SAFETY: kevent is plain data for which all zeros is a valid value.
    unsafe { std::mem::zeroed() }
}

/// What `kqueue` says about a regular file before anything has been read: the bytes between the position and the end, at
/// once. It is a statement about the file's length, not about I/O, which is why a file cannot be read in an event loop by
/// waiting for it to be "readable".
pub fn readable_bytes(f: &File) -> io::Result<i64> {
    let kq = Kqueue::new()?;
    let mut change = empty_event();
    change.ident = f.as_raw_fd() as usize;
    change.filter = libc::EVFILT_READ;
    change.flags = libc::EV_ADD;
    let mut out = empty_event();
    let zero = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    // SAFETY: one change and room for one event, both live for the call.
    let n = check(unsafe { libc::kevent(kq.0, &change, 1, &mut out, 1, &zero) })?;
    Ok(if n == 1 { out.data as i64 } else { 0 })
}

struct Slot {
    // Boxed: the kernel keeps the address of the control block until the request is collected.
    cb: Box<libc::aiocb>,
    buf: AlignedBuf,
    off: u64,
    busy: bool,
}

/// `depth` reads in flight on one thread: submit with `aio_read`, collect from a kqueue. The shape of an `io_uring` loop,
/// with one system call per submission instead of one per batch, and the kernel's own threads doing the reads
/// (`kern.aiothreads`).
pub struct Ring<'f> {
    file: &'f File,
    kq: Kqueue,
    slots: Vec<Slot>,
    block: usize,
    busy: usize,
}

/// A finished read.
pub struct Done {
    pub slot: usize,
    pub off: u64,
}

impl<'f> Ring<'f> {
    pub fn new(file: &'f File, depth: usize, block: usize) -> io::Result<Ring<'f>> {
        let slots = (0..depth)
            // SAFETY: aiocb is plain data; the manual asks for it to be zeroed before use.
            .map(|_| Slot { cb: Box::new(unsafe { std::mem::zeroed() }), buf: AlignedBuf::new(block), off: 0, busy: false })
            .collect();
        Ok(Ring { file, kq: Kqueue::new()?, slots, block, busy: 0 })
    }

    pub fn in_flight(&self) -> usize {
        self.busy
    }

    /// Start a read of one block at `off` in a free slot.
    pub fn submit(&mut self, slot: usize, off: u64) -> io::Result<()> {
        let (fd, kq, block) = (self.file.as_raw_fd(), self.kq.0, self.block);
        let s = &mut self.slots[slot];
        assert!(!s.busy, "slot {slot} already has a read in flight");
        // SAFETY: as in `new`.
        *s.cb = unsafe { std::mem::zeroed() };
        s.cb.aio_fildes = fd;
        s.cb.aio_offset = off as libc::off_t;
        s.cb.aio_buf = s.buf.as_mut_slice().as_mut_ptr().cast();
        s.cb.aio_nbytes = block;
        s.cb.aio_sigevent.sigev_notify = SIGEV_KEVENT;
        s.cb.aio_sigevent.sigev_signo = kq;
        s.cb.aio_sigevent.sigev_value = libc::sigval { sival_ptr: slot as *mut libc::c_void };
        // SAFETY: the control block is boxed and the buffer is its own allocation: neither moves or is freed until the
        // completion is collected, which `wait` does and `drop` insists on.
        check(unsafe { libc::aio_read(&mut *s.cb) })?;
        s.off = off;
        s.busy = true;
        self.busy += 1;
        Ok(())
    }

    /// Block until at least one read has finished and collect one. Its bytes are in `buffer(done.slot)`.
    pub fn wait(&mut self) -> io::Result<Done> {
        assert!(self.busy > 0, "nothing in flight");
        // SAFETY: kevent64_s is plain data for which all zeros is a valid value.
        let mut ev: libc::kevent64_s = unsafe { std::mem::zeroed() };
        // SAFETY: room for one event, no changes, no flags, no timeout.
        check(unsafe { libc::kevent64(self.kq.0, std::ptr::null(), 0, &mut ev, 1, 0, std::ptr::null()) })?;
        assert!(ev.filter == libc::EVFILT_AIO);
        // The event's identifier is the address of the control block.
        let slot = self.slots.iter().position(|s| std::ptr::addr_of!(*s.cb) as u64 == ev.ident).expect("an event for one of our control blocks");
        let s = &mut self.slots[slot];
        assert!(s.busy);
        s.busy = false;
        self.busy -= 1;
        // Delivering the event also reaps the request: `aio_error` and `aio_return` no longer know it. What they would have
        // said is in the two extension words that only `kevent64` carries: the error number and the byte count.
        let (err, got) = (ev.ext[0] as i32, ev.ext[1] as usize);
        if err != 0 {
            return Err(io::Error::from_raw_os_error(err));
        }
        if got != self.block {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, format!("short read of {got} at {}", s.off)));
        }
        Ok(Done { slot, off: s.off })
    }

    pub fn buffer(&self, slot: usize) -> &[u8] {
        &self.slots[slot].buf.as_slice()[..self.block]
    }
}

impl Drop for Ring<'_> {
    /// The kernel may still be writing into the buffers: collect every request before they are freed.
    fn drop(&mut self) {
        while self.busy > 0 {
            if self.wait().is_err() && self.slots.iter().all(|s| !s.busy) {
                break;
            }
        }
    }
}

/// Read the blocks numbered `blocks` through a ring of `depth`, return how many held the right bytes.
pub fn read_blocks_aio(f: &File, block: usize, blocks: &[u64], depth: usize) -> io::Result<usize> {
    let mut ring = Ring::new(f, depth, block)?;
    let mut next = blocks.iter();
    for slot in 0..depth {
        let Some(&b) = next.next() else { break };
        ring.submit(slot, b * block as u64)?;
    }
    let mut ok = 0;
    while ring.in_flight() > 0 {
        let done = ring.wait()?;
        ok += usize::from(check_pattern(ring.buffer(done.slot), done.off));
        if let Some(&b) = next.next() {
            ring.submit(done.slot, b * block as u64)?;
        }
    }
    Ok(ok)
}
