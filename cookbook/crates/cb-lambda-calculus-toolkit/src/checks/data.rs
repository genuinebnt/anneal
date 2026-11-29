//! Church and Scott encodings against integers, and fixed points under call-by-value.

use std::fmt::Write;

use crate::encodings::{church, church_of, decode_bool, decode_church, decode_scott, lib, nf};
use crate::named::show;
use crate::reduce::{Out, Strat, is_lam, run};

/// Church numerals, booleans, pairs, lists and Y-factorial, then Scott numerals and lists, against integers.
pub fn encodings() -> String {
    let mut out = String::new();
    // Church arithmetic against integers
    for m in 0..=5usize {
        for n in 0..=5usize {
            let cm = show(&church(m));
            let cn = show(&church(n));
            let e = |op: &str| church_of(&format!("{op} ({cm}) ({cn})"));
            assert_eq!(e("add"), m + n);
            assert_eq!(e("mul"), m * n);
            if m <= 3 && (1..=3).contains(&n) {
                // exp m n = n m = m^n; n = 0 gives `\x. x`, the eta-reduced numeral 1, which the strict decoder rejects
                assert_eq!(e("exp"), m.pow(n as u32));
            }
            assert_eq!(e("sub"), m.saturating_sub(n));
            let le = nf(&lib(&format!("leq ({cm}) ({cn})"))).unwrap();
            assert_eq!(decode_bool(&le), Some(m <= n));
        }
        assert_eq!(
            church_of(&format!("pred ({})", show(&church(m)))),
            m.saturating_sub(1)
        );
        assert_eq!(church_of(&format!("succ ({})", show(&church(m)))), m + 1);
        assert_eq!(
            decode_bool(&nf(&lib(&format!("iszero ({})", show(&church(m))))).unwrap()),
            Some(m == 0)
        );
    }
    // booleans
    for (a, b) in [(true, true), (true, false), (false, true), (false, false)] {
        let (sa, sb) = (
            if a { "true" } else { "false" },
            if b { "true" } else { "false" },
        );
        assert_eq!(
            decode_bool(&nf(&lib(&format!("and {sa} {sb}"))).unwrap()),
            Some(a && b)
        );
        assert_eq!(
            decode_bool(&nf(&lib(&format!("or {sa} {sb}"))).unwrap()),
            Some(a || b)
        );
        assert_eq!(
            decode_bool(&nf(&lib(&format!("not {sa}"))).unwrap()),
            Some(!a)
        );
    }
    // pairs and lists
    assert_eq!(
        church_of(&format!(
            "fst (pair ({}) ({}))",
            show(&church(7)),
            show(&church(2))
        )),
        7
    );
    assert_eq!(
        church_of(&format!(
            "snd (pair ({}) ({}))",
            show(&church(7)),
            show(&church(2))
        )),
        2
    );
    let list = format!(
        "cons ({}) (cons ({}) (cons ({}) nil))",
        show(&church(1)),
        show(&church(2)),
        show(&church(3))
    );
    assert_eq!(church_of(&format!("sum ({list})")), 6);
    // recursion via Y in normal order
    for (n, want) in [(0, 1), (1, 1), (2, 2), (3, 6)] {
        assert_eq!(
            church_of(&format!("fact ({})", show(&church(n)))),
            want,
            "fact {n}"
        );
    }
    writeln!(
        out,
        "Church numerals, booleans, pairs, lists and Y-factorial agree with integers"
    )
    .unwrap();
    // Scott numerals and lists
    let s3 = String::from("s_succ (s_succ (s_succ s_zero))");
    assert_eq!(decode_scott(&nf(&lib(&s3)).unwrap()), Some(3));
    assert_eq!(
        decode_scott(&nf(&lib(&format!("s_pred ({s3})"))).unwrap()),
        Some(2)
    );
    assert_eq!(decode_scott(&nf(&lib("s_pred s_zero")).unwrap()), Some(0));
    assert_eq!(
        decode_scott(&nf(&lib(&format!("s_add ({s3}) ({s3})"))).unwrap()),
        Some(6)
    );
    assert_eq!(
        church_of("s_len (s_cons id (s_cons id (s_cons id s_nil)))"),
        3
    );
    writeln!(
        out,
        "Scott numerals: O(1) predecessor, add via Y, list length OK"
    )
    .unwrap();
    out
}

/// Y diverges under call-by-value and Z does not; factorial through Z under call-by-value.
pub fn cbv_and_fix() -> String {
    let mut out = String::new();
    // Y under call-by-value diverges, Z does not
    let y_loop = lib(r"Y (\self n. n)");
    assert!(
        matches!(run(&y_loop, Strat::ByValue, 500, 5000), Out::Fuel(_)),
        "Y diverges under CBV"
    );
    assert!(
        matches!(run(&y_loop, Strat::ByName, 500, 5000), Out::Done(..)),
        "Y is fine under call-by-name"
    );
    let z_ok = lib(r"Z (\self n. n)");
    assert!(
        matches!(run(&z_ok, Strat::ByValue, 500, 5000), Out::Done(..)),
        "Z survives call-by-value"
    );
    // fact_cbv under CBV reaches a lambda value; normalising that value (normal order) decodes to 6
    let t = lib(&format!("fact_cbv ({})", show(&church(3))));
    match run(&t, Strat::ByValue, 200_000, 100_000) {
        Out::Done(v, n) => {
            assert!(is_lam(&v));
            assert_eq!(decode_church(&nf(&v).unwrap()), Some(6));
            writeln!(
                out,
                "fact_cbv 3 via Z under call-by-value: value in {n} steps, decodes to 6"
            )
            .unwrap();
        }
        Out::Fuel(n) => panic!("CBV factorial ran out of fuel after {n} steps"),
    }
    out
}
