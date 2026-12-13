use dbperf_numa::delegate::*;
use dbperf_numa::sim::*;
use dbperf_numa::topology::*;

#[test]
fn cpu_lists_parse_and_bad_ones_are_refused() {
    assert_eq!(parse_cpulist("0-3,8,10-11\n").unwrap(), vec![0, 1, 2, 3, 8, 10, 11]);
    assert_eq!(parse_cpulist("").unwrap(), Vec::<usize>::new());
    assert_eq!(parse_cpulist("5").unwrap(), vec![5]);
    assert!(parse_cpulist("3-1").is_err());
    assert!(parse_cpulist("a-b").is_err());
    assert!(parse_cpulist("1,x").is_err());
}

#[test]
fn topology_is_built_from_lists_in_node_order_and_the_real_one_is_sane() {
    let t = from_lists(&[(1, "4-7".into()), (0, "0-3".into())]).unwrap();
    assert_eq!(t.nodes, vec![vec![0, 1, 2, 3], vec![4, 5, 6, 7]]);
    let r = read();
    assert!(!r.nodes.is_empty());
    assert!(r.nodes.iter().all(|c| !c.is_empty()));
}

fn machine() -> Machine {
    Machine { nodes: 2, workers_per_node: 4, remote: 1.6, bw: 4.0 }
}

#[test]
fn the_scheduler_runs_every_morsel_exactly_once() {
    for p in [Placement::FirstTouchOneNode, Placement::Interleaved, Placement::Partitioned] {
        for pol in [Policy::Naive, Policy::LocalFirst] {
            for n in [0usize, 1, 7, 64, 1000] {
                let home = place(n, 2, p);
                let o = run(machine(), &home, pol);
                assert!(o.processed.iter().all(|&c| c == 1), "{p:?} {pol:?} n {n}");
            }
        }
    }
}

#[test]
fn local_first_on_partitioned_data_reads_nothing_remote_and_beats_naive() {
    let home = place(4000, 2, Placement::Partitioned);
    let naive = run(machine(), &home, Policy::Naive);
    let local = run(machine(), &home, Policy::LocalFirst);
    assert!(local.remote_fraction < 0.01, "{}", local.remote_fraction);
    assert!(naive.remote_fraction > 0.3, "{}", naive.remote_fraction);
    assert!(local.makespan < naive.makespan, "{} vs {}", local.makespan, naive.makespan);
}

#[test]
fn data_all_on_one_node_cannot_be_fixed_by_scheduling() {
    let home = place(4000, 2, Placement::FirstTouchOneNode);
    let local = run(machine(), &home, Policy::LocalFirst);
    let part = run(machine(), &place(4000, 2, Placement::Partitioned), Policy::LocalFirst);
    // half the workers read remotely, and node 0's memory is the one bottleneck
    assert!(local.remote_fraction > 0.3);
    assert!(local.makespan > part.makespan * 1.3, "{} vs {}", local.makespan, part.makespan);
}

#[test]
fn with_no_remote_penalty_and_enough_bandwidth_placement_does_not_matter() {
    let flat = Machine { nodes: 2, workers_per_node: 4, remote: 1.0, bw: 100.0 };
    let a = run(flat, &place(2000, 2, Placement::FirstTouchOneNode), Policy::Naive).makespan;
    let b = run(flat, &place(2000, 2, Placement::Partitioned), Policy::LocalFirst).makespan;
    assert!((a - b).abs() / a < 0.05, "{a} vs {b}");
}

#[test]
fn shared_delegated_and_owned_apply_every_update_exactly_once() {
    for threads in [1usize, 2, 4] {
        for hot in [false, true] {
            let keys = 5000;
            let ops = make_ops(keys, threads, 20_000, hot, false, 3);
            let want = expected(keys, &ops);
            assert_eq!(shared(keys, threads, &ops), want, "shared t{threads} hot{hot}");
            assert_eq!(delegated(keys, threads, &ops, 64), want, "delegated t{threads} hot{hot}");
            let own = make_ops(keys, threads, 20_000, hot, true, 3);
            assert_eq!(owned(keys, threads, &own), expected(keys, &own), "owned t{threads} hot{hot}");
        }
    }
}

#[test]
fn interleaved_data_read_in_order_is_about_half_remote_not_by_accident_zero() {
    let o = run(machine(), &place(4000, 2, Placement::Interleaved), Policy::Naive);
    assert!(o.remote_fraction > 0.3 && o.remote_fraction < 0.7, "{}", o.remote_fraction);
    let l = run(machine(), &place(4000, 2, Placement::Interleaved), Policy::LocalFirst);
    assert!(l.remote_fraction < 0.01 && l.makespan < o.makespan);
}

#[test]
fn a_ping_pong_hands_the_line_over_and_reports_where_each_side_ran() {
    use dbperf_numa::cluster::ping_pong;
    use perf_measure::env::Qos;
    for classes in [[None, None], [Some(Qos::UserInteractive), Some(Qos::Background)]] {
        let p = ping_pong(classes, 10_000);
        assert!(p.round_ns > 0.0);
        if cfg!(any(target_os = "linux", target_os = "macos")) {
            assert!(p.cpus.iter().all(|c| !c.is_empty()), "{p:?}");
        }
    }
}
