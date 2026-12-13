//! The public API, used the way a reader would use it: run transactions on an engine, and use a storage scheme alone.

use mvcc_version_storage_gc::{
    COLS, Cc, Eng, Entry, Gc, Kind, Lookup, Row, Scheme, Stamp, Storage, Ts, TxState, TxTable, Vis,
    make_store, visible,
};

#[test]
fn a_snapshot_reader_never_sees_a_later_commit() {
    for scheme in [Scheme::O2N, Scheme::N2O, Scheme::TimeTravel, Scheme::Delta] {
        let mut e = Eng::new(Cc::MvoccLite, Gc::Cooperative, scheme, 4, 2, true);
        e.begin(0);
        e.begin(1);
        e.write(1, 2, 5, 42).unwrap();
        let committed_at: Ts = e.commit(1).unwrap();
        let seen: Row = e.read(0, 2).unwrap();
        assert_eq!(
            seen[5], 0,
            "{scheme:?}: the reader's snapshot is older than ts {committed_at}"
        );
        e.commit(0).unwrap();
        e.finish();
    }
}

#[test]
fn a_history_runs_step_by_step() {
    let mut e = Eng::new(Cc::Mvto, Gc::Epoch, Scheme::Delta, 3, 2, true);
    let ops = [
        (0, Kind::Read(0)), // begins the transaction in slot 0
        (0, Kind::Write(1, 0, 7)),
        (1, Kind::Read(0)),
        (0, Kind::Commit),
        (1, Kind::Read(1)),
        (1, Kind::Abort),
    ];
    for (i, &(slot, kind)) in ops.iter().enumerate() {
        e.step(slot, kind, i + 1);
    }
    e.finish();
}

#[test]
fn a_store_and_the_visibility_rule_on_their_own() {
    let mut st = make_store(Scheme::TimeTravel);
    st.load(0, [1; COLS]);
    st.install(0, [2; COLS], 5);
    let tt: TxTable = [(
        5,
        Entry {
            ts: 10,
            state: TxState::Committed,
        },
    )]
    .into();
    assert_eq!(
        visible(&tt, 0, 9, Stamp::Tx(5), Stamp::Inf),
        Vis::No,
        "committed at 10, after ts 9"
    );
    let read = |st: &mut Box<dyn Storage>, ts| {
        let found: Lookup = st.lookup(0, &mut |b, e| visible(&tt, 0, ts, b, e));
        found.row
    };
    assert_eq!(read(&mut st, 9), Some([1; COLS]));
    assert_eq!(read(&mut st, 10), Some([2; COLS]));
    assert_eq!(
        st.newest(0).0,
        Stamp::Tx(5),
        "the commit never rewrote the version's stamp"
    );
}
