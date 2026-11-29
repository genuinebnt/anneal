//! Automata: the blinker, block and glider behave, rule 90 is Pascal's triangle mod 2, and Gray-Scott stays in range
//! and forms a pattern.

use crate::automata::{GrayScott, Life, eca_run, eca_step, laplacian};
use crate::noise::Rng;

pub fn test_life_and_eca() {
    let blinker = Life::new(8, 8, &[(3, 4), (4, 4), (5, 4)]);
    assert!(
        blinker.step() != blinker && blinker.step().step() == blinker,
        "blinker has period 2"
    );
    let block = Life::new(8, 8, &[(2, 2), (3, 2), (2, 3), (3, 3)]);
    assert!(block.step() == block, "block is a still life");
    let glider_cells = [(1, 0), (2, 1), (0, 2), (1, 2), (2, 2)];
    let g0 = Life::new(20, 20, &glider_cells);
    let g4 = (0..4).fold(g0.clone(), |g, _| g.step());
    let moved: Vec<(usize, usize)> = glider_cells.iter().map(|&(x, y)| (x + 1, y + 1)).collect();
    assert!(
        g4 == Life::new(20, 20, &moved),
        "glider moves by (1,1) every 4 generations"
    );
    let g80 = (0..80).fold(g0.clone(), |g, _| g.step());
    assert!(
        g80 == g0,
        "on a 20x20 torus the glider returns home after 80 generations"
    );
    println!("life: blinker p2, block still, glider (+1,+1)/4 gens verified; glider after 4 gens:");
    for y in 0..6 {
        println!(
            "    {}",
            (0..8)
                .map(|x| if g4.c[y * 20 + x] { '#' } else { '.' })
                .collect::<String>()
        );
    }
    // Rule 90 == Pascal's triangle mod 2 (single seed, zero-padded)
    let t = 64;
    let width = 2 * t + 3;
    let rows = eca_run(width, t, 90);
    let mut pascal = vec![vec![1u8]];
    for n in 1..t {
        let p = &pascal[n - 1];
        pascal.push(
            (0..=n)
                .map(|k| (if k > 0 { p[k - 1] } else { 0 } + if k < n { p[k] } else { 0 }) % 2)
                .collect(),
        );
    }
    let c = width / 2;
    for n in 0..t {
        for k in 0..=n {
            // C(n,k) sits at column c + (2k - n)
            assert_eq!(
                rows[n][(c as i64 + 2 * k as i64 - n as i64) as usize],
                pascal[n][k],
                "rule 90 row {n} col {k}"
            );
        }
    }
    for n in [1usize, 3, 7, 15, 31] {
        assert_eq!(
            rows[n].iter().map(|&v| v as usize).sum::<usize>(),
            n + 1,
            "row 2^k-1 is all odd"
        );
    }
    // generic rule sanity: 204 identity, 170 copies the right neighbour, 240 the left, 0 clears, 255 fills
    let mut r = Rng(5);
    let row: Vec<u8> = (0..40).map(|_| (r.next() & 1) as u8).collect();
    assert_eq!(eca_step(&row, 204), row);
    assert_eq!(&eca_step(&row, 170)[..39], &row[1..]);
    assert_eq!(&eca_step(&row, 240)[1..], &row[..39]);
    assert!(
        eca_step(&row, 0).iter().all(|&v| v == 0) && eca_step(&row, 255).iter().all(|&v| v == 1)
    );
    println!(
        "eca: rule 90 equals Pascal's triangle mod 2 for {t} rows; rules 204/170/240/0/255 behave as specified"
    );
}

pub(crate) fn test_gray_scott() -> GrayScott {
    let mut r = Rng(3);
    let field: Vec<f64> = (0..32 * 32).map(|_| r.f()).collect();
    let total: f64 = (0..32)
        .flat_map(|y| (0..32).map(move |x| (x, y)))
        .map(|(x, y)| laplacian(&field, 32, x, y))
        .sum();
    assert!(
        total.abs() < 1e-9,
        "periodic Laplacian sums to zero (diffusion conserves mass)"
    );
    let mut gs = GrayScott::new(64, 0.035, 0.065, 11);
    for s in 0..4000 {
        gs.step();
        if s % 500 == 0 {
            assert!(
                gs.u.iter()
                    .chain(&gs.v)
                    .all(|&x| (-1e-9..=1.0 + 1e-9).contains(&x)),
                "concentrations stay in [0,1]"
            );
        }
    }
    let m = gs.v.iter().sum::<f64>() / gs.v.len() as f64;
    let var = gs.v.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / gs.v.len() as f64;
    assert!(
        var > 1e-4 && m > 0.0,
        "a pattern formed (variance {var:.4})"
    );
    println!("gray-scott: 4000 steps on 64x64, v mean {m:.3}, variance {var:.4} (pattern present)");
    gs
}
