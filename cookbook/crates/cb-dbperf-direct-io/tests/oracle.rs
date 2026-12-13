#![cfg(target_os = "linux")]
use dbperf_dio::dio::*;
use perf_measure::rng::Rng;
use std::fs::OpenOptions;
use std::os::unix::fs::FileExt;

fn path(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("dbperf-dio-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

#[test]
fn aligned_buffers_are_aligned_and_rounded() {
    for len in [1usize, 4095, 4096, 4097, 1 << 20] {
        let b = AlignedBuf::new(len);
        assert_eq!(b.as_slice().as_ptr() as usize % ALIGN, 0);
        assert!(b.len() >= len && b.len() % ALIGN == 0);
    }
}

#[test]
fn buffered_and_direct_reads_return_the_bytes_written() {
    let p = path("rw");
    let size = 8u64 << 20;
    make_file(&p, size).unwrap();
    let direct = match open_direct_read(&p) {
        Ok(f) => f,
        Err(e) => return eprintln!("skip: this file system refuses O_DIRECT ({e})"),
    };
    let buffered = OpenOptions::new().read(true).open(&p).unwrap();
    let mut r = Rng(3);
    for block in [4096usize, 16384, 65536] {
        let n = size / block as u64;
        let blocks: Vec<u64> = (0..200).map(|_| r.below(n)).collect();
        let mut buf = AlignedBuf::new(block);
        assert_eq!(read_blocks(&direct, block, &blocks, &mut buf), blocks.len(), "direct, block {block}");
        assert_eq!(read_blocks(&buffered, block, &blocks, &mut buf), blocks.len(), "buffered, block {block}");
    }
    let _ = std::fs::remove_file(p);
}

#[test]
fn a_misaligned_direct_read_is_refused_not_silently_wrong() {
    let p = path("mis");
    make_file(&p, 1 << 20).unwrap();
    let Ok(f) = open_direct_read(&p) else { return eprintln!("skip: no O_DIRECT here") };
    let mut buf = AlignedBuf::new(8192);
    // offset not a multiple of the block size
    assert!(f.read_exact_at(&mut buf.as_mut_slice()[..4096], 100).is_err());
    // buffer not aligned
    assert!(f.read_exact_at(&mut buf.as_mut_slice()[1..4097], 0).is_err());
    // length not a multiple
    assert!(f.read_exact_at(&mut buf.as_mut_slice()[..1000], 0).is_err());
    // the aligned call works
    f.read_exact_at(&mut buf.as_mut_slice()[..4096], 4096).unwrap();
    assert!(check_pattern(&buf.as_slice()[..4096], 4096));
    let _ = std::fs::remove_file(p);
}

#[test]
fn direct_writes_are_visible_to_buffered_reads_with_and_without_dsync() {
    for dsync in [false, true] {
        let p = path(&format!("w{dsync}"));
        let Ok(f) = open_direct_write(&p, dsync) else { return eprintln!("skip: no O_DIRECT here") };
        let mut buf = AlignedBuf::new(64 << 10);
        for blk in 0..16u64 {
            let off = blk * 65536;
            fill_pattern(buf.as_mut_slice(), off);
            f.write_all_at(buf.as_slice(), off).unwrap();
        }
        let b = OpenOptions::new().read(true).open(&p).unwrap();
        let mut got = vec![0u8; 1 << 20];
        b.read_exact_at(&mut got, 0).unwrap();
        assert!(check_pattern(&got, 0), "dsync {dsync}");
        let _ = std::fs::remove_file(p);
    }
}
