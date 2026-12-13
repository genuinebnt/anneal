//! The checks: every variant against the scalar reference on random, boundary and planted inputs, and UTF-8 validation
//! against `std::str::from_utf8`. The binary and the tests both run them. A failed check panics with the old message.

use crate::{Kernels, Rng, best, validate_utf8};
fn rel_close(got: f32, want: f32, scale: f32) -> bool {
    (got - want).abs() <= 1e-4 * scale + 1e-6
}

/// Compare every kernel of `k` with the scalar reference `r` on one byte input pair.
fn check_bytes(k: &Kernels, r: &Kernels, d: &[u8], e: &[u8], needle: u8) {
    let ctx = || {
        format!(
            "{} len={} ptr%64={}",
            k.name,
            d.len(),
            d.as_ptr() as usize % 64
        )
    };
    assert_eq!((k.sum_u8)(d), (r.sum_u8)(d), "sum_u8 {}", ctx());
    assert_eq!((k.max_u8)(d), (r.max_u8)(d), "max_u8 {}", ctx());
    assert_eq!(
        (k.find_byte)(d, needle),
        (r.find_byte)(d, needle),
        "find_byte {}",
        ctx()
    );
    assert_eq!(
        (k.count_byte)(d, needle),
        (r.count_byte)(d, needle),
        "count_byte {}",
        ctx()
    );
    assert_eq!(
        (k.ascii_prefix)(d),
        (r.ascii_prefix)(d),
        "ascii_prefix {}",
        ctx()
    );
    assert_eq!((k.popcount)(d), (r.popcount)(d), "popcount {}", ctx());
    let (mut o1, mut o2) = (vec![0u8; d.len()], vec![0u8; d.len()]);
    (k.sat_add)(d, &e[..d.len()], &mut o1);
    (r.sat_add)(d, &e[..d.len()], &mut o2);
    assert_eq!(o1, o2, "sat_add {}", ctx());
}

fn random_char(rng: &mut Rng) -> char {
    loop {
        let cp = match rng.below(10) {
            0..=6 => rng.below(0x80),
            7 => 0x80 + rng.below(0x780),
            8 => 0x800 + rng.below(0xF800),
            _ => 0x10000 + rng.below(0x100000),
        } as u32;
        if let Some(c) = char::from_u32(cp) {
            return c;
        }
    }
}

pub fn run_tests(vars: &[Kernels]) {
    let r = &vars[0];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    const ITERS: usize = 5000;
    let mut base = vec![0u8; 64 + 300];
    let mut base2 = vec![0u8; 64 + 300];
    let u32s: Vec<u32> = (0..400).map(|_| rng.next() as u32).collect();
    let fi: Vec<f32> = (0..400).map(|_| rng.below(16) as f32).collect(); // integer-valued: every association order is exact
    let fj: Vec<f32> = (0..400).map(|_| rng.below(16) as f32).collect();
    let fr: Vec<f32> = (0..400)
        .map(|_| (rng.below(2_000_001) as f32 - 1e6) / 1e6)
        .collect();
    let fq: Vec<f32> = (0..400)
        .map(|_| (rng.below(2_000_001) as f32 - 1e6) / 1e6)
        .collect();
    let mut checks = 0usize;
    for it in 0..ITERS {
        let len = rng.below(300) as usize;
        let off = it % 64; // sweeps every start alignment 0..64
        let mode = rng.below(7);
        for i in 0..len + 64 {
            let rnd = rng.next() as u8;
            base[i] = match mode {
                0 => rnd,
                1 => rnd & 0x7F, // all ASCII
                2 => rnd & 0x7F, // ASCII with one high byte planted below
                3 => 0x41,       // all equal
                4 => 0,          // all zero
                5 => 0xFF,       // all ones: saturation everywhere
                _ => rnd | 0x80, // all non-ASCII
            };
            base2[i] = if mode == 5 { 0xFF } else { rng.next() as u8 };
        }
        if mode == 2 && len > 0 {
            base[off + rng.below(len as u64) as usize] = 0x80 | rng.next() as u8;
        }
        let d = &base[off..off + len];
        let needle = if len > 0 && rng.below(2) == 0 {
            d[rng.below(len as u64) as usize]
        } else {
            rng.next() as u8
        };
        for k in vars {
            check_bytes(k, r, d, &base2[off..], needle);
            let (s32, fa, fb) = (
                &u32s[off..off + len],
                &fi[off..off + len],
                &fj[off..off + len],
            );
            assert_eq!((k.sum_u32)(s32), (r.sum_u32)(s32), "sum_u32 {}", k.name);
            assert_eq!((k.sum_f32)(fa), (r.sum_f32)(fa), "sum_f32 exact {}", k.name);
            assert_eq!(
                (k.dot_f32)(fa, fb),
                (r.dot_f32)(fa, fb),
                "dot_f32 exact {}",
                k.name
            );
            // random floats: only close, because the order of additions differs
            let (xa, xb) = (&fr[off..off + len], &fq[off..off + len]);
            let sabs: f32 = xa.iter().map(|x| x.abs()).sum();
            assert!(
                rel_close((k.sum_f32)(xa), (r.sum_f32)(xa), sabs),
                "sum_f32 rand {}",
                k.name
            );
            let dabs: f32 = xa.iter().zip(xb).map(|(x, y)| (x * y).abs()).sum();
            assert!(
                rel_close((k.dot_f32)(xa, xb), (r.dot_f32)(xa, xb), dabs),
                "dot_f32 rand {}",
                k.name
            );
            checks += 1;
        }
    }
    // all-equal / all-zero / boundary patterns at every length 0..=130 and every offset 0..64
    for pat in [0x00u8, 0x7F, 0x80, 0xFF, 0x41] {
        base.iter_mut().for_each(|b| *b = pat);
        base2.iter_mut().for_each(|b| *b = pat);
        for len in 0..=130 {
            for off in 0..64 {
                for k in vars {
                    check_bytes(k, r, &base[off..off + len], &base2[off..], pat);
                    check_bytes(k, r, &base[off..off + len], &base2[off..], pat ^ 1);
                    checks += 2;
                }
            }
        }
    }
    // a single planted non-ASCII/needle byte at EVERY position of every length (block-boundary off-by-ones)
    for len in 0..=130usize {
        for pos in 0..len {
            for off in [0usize, 1, 7, 15, 16, 31, 32, 33, 63] {
                base.iter_mut().for_each(|b| *b = 0x61);
                base[off + pos] = 0xC3;
                let d = &base[off..off + len];
                for k in vars {
                    assert_eq!(
                        (k.find_byte)(d, 0xC3),
                        Some(pos),
                        "{} find pos {pos} len {len}",
                        k.name
                    );
                    assert_eq!(
                        (k.ascii_prefix)(d),
                        pos,
                        "{} ascii pos {pos} len {len}",
                        k.name
                    );
                    assert_eq!((k.count_byte)(d, 0xC3), 1);
                    assert_eq!((k.max_u8)(d), 0xC3);
                    assert_eq!((k.find_byte)(d, 0x62), None);
                    checks += 5;
                }
            }
        }
    }
    // 255-block counter flush (u8 lanes) and long runs: 70_000 equal bytes
    let big = vec![7u8; 70_000];
    for k in vars {
        assert_eq!((k.count_byte)(&big, 7), 70_000, "{}", k.name);
        assert_eq!((k.sum_u8)(&big), 490_000);
        assert_eq!((k.popcount)(&big), 3 * 70_000);
        assert_eq!((k.ascii_prefix)(&big), 70_000);
    }
    println!(
        "byte/float/int kernels: {checks} random+boundary checks across {} variants, all equal to scalar",
        vars.len()
    );

    // ---- UTF-8: every variant vs std::str::from_utf8
    let mut n_utf = 0usize;
    for it in 0..ITERS {
        let mut buf: Vec<u8> = Vec::new();
        let kind = rng.below(5);
        let target = rng.below(300) as usize;
        if kind == 0 {
            buf.extend((0..target).map(|_| rng.next() as u8));
        } else {
            let mut s = String::new();
            while s.len() < target {
                s.push(random_char(&mut rng));
            }
            buf = s.into_bytes();
            match kind {
                2 if !buf.is_empty() => {
                    let p = rng.below(buf.len() as u64) as usize;
                    buf[p] = rng.next() as u8; // mutate one byte
                }
                3 if !buf.is_empty() => buf.truncate(rng.below(buf.len() as u64) as usize), // maybe cut mid-char
                _ => {}
            }
        }
        let off = it % 64;
        base[off..off + buf.len()].copy_from_slice(&buf);
        let s = &base[off..off + buf.len()];
        let want = std::str::from_utf8(s).is_ok();
        for k in vars {
            assert_eq!(validate_utf8(k, s), want, "utf8 {} {:02x?}", k.name, s);
            n_utf += 1;
        }
    }
    for bad in [
        &[0xED, 0xA0, 0x80][..],
        &[0xF4, 0x90, 0x80, 0x80],
        &[0xC0, 0x80],
        &[0xE0, 0x80, 0x80],
        &[0xF0, 0x80, 0x80, 0x80],
        &[0xC2],
        &[0xF5, 0x80, 0x80, 0x80],
        &[0x80],
    ] {
        for k in vars {
            assert!(!validate_utf8(k, bad), "{} accepted {:02x?}", k.name, bad);
        }
    }
    for good in ["", "a", "é", "€", "𐍈", "\u{10FFFF}", "\u{D7FF}", "\u{E000}"] {
        for k in vars {
            assert!(validate_utf8(k, good.as_bytes()));
        }
    }
    // exhaustive: every 1-, 2-byte sequence and every 3-byte sequence starting E0..EF, with an ASCII prefix of 31 bytes so the SIMD block boundary is crossed
    let best = best();
    let mut v = vec![b'x'; 31];
    for b0 in 0..=255u8 {
        for b1 in 0..=255u8 {
            v.truncate(31);
            v.extend([b0, b1]);
            assert_eq!(
                validate_utf8(best, &v),
                std::str::from_utf8(&v).is_ok(),
                "{v:02x?}"
            );
            if (0xE0..=0xF4).contains(&b0) {
                for b2 in [0x00, 0x7F, 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0] {
                    for tail in [&[][..], &[0x80, 0x80]] {
                        v.truncate(31);
                        v.extend([b0, b1, b2]);
                        v.extend(tail);
                        assert_eq!(
                            validate_utf8(best, &v),
                            std::str::from_utf8(&v).is_ok(),
                            "{v:02x?}"
                        );
                        n_utf += 1;
                    }
                }
            }
            n_utf += 1;
        }
    }
    println!(
        "utf-8 validation: {n_utf} cases (random, mutated, truncated, exhaustive 2-byte, 3/4-byte structure) agree with std::str::from_utf8"
    );
}
