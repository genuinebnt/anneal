//! Section 3: the scenario's fragments reassemble, random datagrams survive any MTU, order and duplicates, and the
//! classic fragment attacks are refused.

use crate::builders::ipv4_packet;
use crate::corpus::{A4, B4, Rng};
use crate::reassembly::{Reasm, Reassembler, fragment_v4};

pub fn reassemble_scenario(whole: &[u8]) -> String {
    let mut re = Reassembler::new(64, 128);
    let fr = fragment_v4(whole, 1500);
    let mut results = Vec::new();
    for i in [2usize, 0, 1, 0] {
        results.push(re.add(&fr[i]));
    }
    assert_eq!(results[0], Reasm::Pending);
    assert_eq!(
        results[2],
        Reasm::Complete(whole.to_vec()),
        "out-of-order fragments reassemble to the original packet"
    );
    "-- reassembly: fragments arrived as 3,1,2,1(dup): original 3028-byte packet rebuilt byte-for-byte".to_string()
}

pub fn reassembly_property(rng: &mut Rng) -> String {
    for case in 0..400 {
        let n = 1 + rng.below(6000);
        let payload: Vec<u8> = (0..n).map(|_| rng.next() as u8).collect();
        let orig = ipv4_packet(17, A4, B4, case as u16, 0, 64, &[], &payload);
        let mut frs = fragment_v4(&orig, 28 + rng.below(1500));
        for _ in 0..if frs.len() > 1 { rng.below(3) } else { 0 } {
            let i = rng.below(frs.len());
            frs.push(frs[i].clone());
        }
        for i in (1..frs.len()).rev() {
            frs.swap(i, rng.below(i + 1));
        }
        let mut done = None;
        let mut re = Reassembler::new(8, 4096);
        for f in &frs {
            match re.add(f) {
                Reasm::Complete(p) => {
                    // duplicates arriving after completion can start (and finish) a second copy: it must be identical
                    assert!(done.as_ref().is_none_or(|d| *d == p));
                    done = Some(p);
                }
                Reasm::Rejected(why) => panic!("valid fragments rejected: {why}"),
                Reasm::Pending => {}
            }
        }
        assert_eq!(done.expect("must complete"), orig);
    }
    "-- reassembly property test: 400 random datagrams x random MTU x shuffle x duplicates -> exact"
        .to_string()
}

pub fn reassembly_attacks() -> String {
    let payload: Vec<u8> = (0..200u8).collect();
    let mk = |off: usize, mf: bool, data: &[u8]| {
        ipv4_packet(
            17,
            A4,
            B4,
            4242,
            ((off / 8) as u16) | if mf { 0x2000 } else { 0 },
            64,
            &[],
            data,
        )
    };
    let mut re = Reassembler::new(64, 128);
    assert_eq!(re.add(&mk(0, true, &payload[..96])), Reasm::Pending);
    let evil = re.add(&mk(40, true, &[0xEE; 96])); // overlaps bytes 40..96 with DIFFERENT data
    assert!(
        matches!(evil, Reasm::Rejected(m) if m.contains("overlap")),
        "{evil:?}"
    );
    assert_eq!(
        re.table.len(),
        0,
        "poisoned datagram dropped, nothing retained"
    );
    // identical overlap (a retransmitted fragment) is tolerated
    assert_eq!(re.add(&mk(0, true, &payload[..96])), Reasm::Pending);
    assert_eq!(re.add(&mk(0, true, &payload[..96])), Reasm::Pending);
    assert!(
        matches!(re.add(&mk(65520, false, &[0; 100])), Reasm::Rejected(m) if m.contains("65535"))
    );
    assert!(
        matches!(re.add(&mk(8, true, &[0; 13])), Reasm::Rejected(_)),
        "MF fragment must be a multiple of 8"
    );
    // fragment flood: table bounded, per-datagram fragments bounded
    let mut re = Reassembler::new(16, 8);
    for id in 0..1000u16 {
        let p = ipv4_packet(17, A4, B4, id, 0x2000 | 1, 64, &[], &[0u8; 8]);
        re.add(&p);
    }
    assert!(re.table.len() <= 16 && re.evicted >= 984);
    format!(
        "-- attacks: teardrop overlap rejected and dropped, ping-of-death size rejected, flood of 1000 datagrams held to a 16-entry table ({} evicted)",
        re.evicted
    )
}
