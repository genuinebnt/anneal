#![cfg(target_os = "macos")]
use dbperf_dio::mac::*;
use perf_measure::rng::Rng;
use std::fs::File;
use std::os::unix::fs::FileExt;

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dbperf-dio-mac-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn aligned_buffers_are_aligned_to_the_page_and_rounded() {
    for len in [1usize, 16383, 16384, 16385, 1 << 20] {
        let b = AlignedBuf::new(len);
        assert_eq!(b.as_slice().as_ptr() as usize % ALIGN, 0);
        assert!(b.len() >= len && b.len() % ALIGN == 0);
    }
}

#[test]
fn buffered_uncached_and_kqueue_reads_return_the_bytes_written() {
    let d = dir("rw");
    let p = d.join("data");
    let size = 8u64 << 20;
    make_file_uncached(&p, size).unwrap();
    let uncached = open_uncached_read(&p).unwrap();
    let buffered = File::open(&p).unwrap();
    let mut r = Rng(3);
    for block in [4096usize, 16384, 65536] {
        let blocks: Vec<u64> = (0..200).map(|_| r.below(size / block as u64)).collect();
        let mut buf = AlignedBuf::new(block);
        assert_eq!(read_blocks(&uncached, block, &blocks, &mut buf), blocks.len(), "uncached, block {block}");
        assert_eq!(read_blocks(&buffered, block, &blocks, &mut buf), blocks.len(), "buffered, block {block}");
        for depth in [1usize, 3, 32] {
            assert_eq!(read_blocks_aio(&uncached, block, &blocks, depth).unwrap(), blocks.len(), "aio depth {depth}, block {block}");
        }
        assert_eq!(read_blocks_aio(&uncached, block, &[], 4).unwrap(), 0);
    }
    std::fs::remove_dir_all(d).unwrap();
}

/// The contract `O_DIRECT` has and `F_NOCACHE` does not: a misaligned read is served, correctly, not refused.
#[test]
fn a_misaligned_uncached_read_is_served_not_refused() {
    let d = dir("mis");
    let p = d.join("data");
    make_file_uncached(&p, 1 << 20).unwrap();
    let f = open_uncached_read(&p).unwrap();
    let mut buf = AlignedBuf::new(32768);
    for (at, len, off) in [(0usize, 4096usize, 100u64), (1, 4096, 0), (0, 1000, 0), (3, 17, 16385)] {
        let dst = &mut buf.as_mut_slice()[at..at + len];
        f.read_exact_at(dst, off).unwrap();
        assert!(check_pattern(dst, off), "at {at} len {len} off {off}");
    }
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn a_read_past_the_end_is_an_error_not_a_short_buffer() {
    let d = dir("eof");
    let p = d.join("data");
    make_file_uncached(&p, 40_000).unwrap();
    let f = open_uncached_read(&p).unwrap();
    assert!(read_blocks_aio(&f, 16384, &[2], 2).is_err());
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn eviction_empties_the_cache_and_a_read_fills_it_again() {
    let d = dir("evict");
    let p = d.join("data");
    make_file(&p, 4 << 20).unwrap(); // written through the cache
    evict(&p).unwrap();
    let (before, pages) = resident_pages(&p).unwrap();
    assert_eq!(before, 0, "of {pages} pages");
    std::fs::read(&p).unwrap();
    let (after, _) = resident_pages(&p).unwrap();
    assert_eq!(after, pages);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn kqueue_calls_a_regular_file_readable_before_any_read() {
    let d = dir("kq");
    let p = d.join("data");
    make_file_uncached(&p, 1 << 20).unwrap();
    let f = open_uncached_read(&p).unwrap();
    assert_eq!(readable_bytes(&f).unwrap(), 1 << 20);
    std::fs::remove_dir_all(d).unwrap();
}

#[test]
fn uncached_writes_are_visible_to_buffered_reads_with_and_without_dsync() {
    let d = dir("w");
    for dsync in [false, true] {
        let p = d.join(format!("w{dsync}"));
        let f = open_uncached_write(&p, dsync).unwrap();
        let mut buf = AlignedBuf::new(64 << 10);
        for blk in 0..16u64 {
            fill_pattern(buf.as_mut_slice(), blk * 65536);
            f.write_all_at(buf.as_slice(), blk * 65536).unwrap();
        }
        plain_fsync(&f).unwrap();
        barrier_fsync(&f).unwrap();
        f.sync_all().unwrap();
        assert!(check_pattern(&std::fs::read(&p).unwrap(), 0), "dsync {dsync}");
    }
    std::fs::remove_dir_all(d).unwrap();
}
