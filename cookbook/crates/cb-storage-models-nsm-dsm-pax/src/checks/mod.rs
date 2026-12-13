//! The checks. `cargo test` runs each one as a test (`tests/checks.rs`), and the binary runs them all, in the order
//! of the old single file, printing their tables as they go. Each panics with a message that names the layout when
//! something is wrong.

mod workload; // the seeded rows, the queries, the oracle

use crate::meter::Cost;
use crate::{Dsm, Layout, Meter, NCOLS, Nsm, PAGE, Pax, Pred, Row, Val};
use workload::{KINDS, build, gen_queries, gen_rows, oracle, run};

#[cfg(test)]
pub(crate) use workload::gen_rows as sample_rows;

/// The 20 000 rows and the four layouts built from them: NSM, DSM, PAX and PAX with a dictionary.
pub struct Lab {
    rows: Vec<Row>,
    layouts: Vec<Box<dyn Layout>>,
}

/// The cost of each query kind on each layout, summed over the 500 random queries.
pub struct Costs(Vec<Vec<Cost>>);

/// Builds the four layouts and checks what an insert costs in each.
pub fn build_layouts() -> Lab {
    let rows = gen_rows(20_000);
    let mut layouts: Vec<Box<dyn Layout>> = vec![
        Box::new(Nsm::new()),
        Box::new(Dsm::new()),
        Box::new(Pax::new(false)),
        Box::new(Pax::new(true)),
    ];
    let ins = build(&mut layouts, &rows);
    println!("{} rows, {} byte pages", rows.len(), PAGE);
    println!("{:<10} {:>10} {:>14}", "layout", "pages", "pages/insert");
    for (l, i) in layouts.iter().zip(&ins) {
        println!("{:<10} {:>10} {:>14.2}", l.name(), l.num_pages(), i);
    }
    // OLTP insert cost: row-wise layouts write one page, DSM one page per column.
    assert_eq!(ins[0], 1.0);
    assert_eq!(ins[1], NCOLS as f64);
    assert_eq!(ins[2], 1.0);
    assert!(
        layouts[3].num_pages() < layouts[2].num_pages(),
        "dictionary encoding packs more rows per page"
    );
    assert!(
        layouts[2].num_pages() <= layouts[0].num_pages() * 11 / 10 + 1,
        "PAX pays little space overhead vs NSM"
    );
    Lab { rows, layouts }
}

/// 500 random queries on every layout, each against the oracle; returns what they cost.
pub fn check_oracle(lab: &Lab) -> Costs {
    let (rows, layouts) = (&lab.rows, &lab.layouts);

    let queries = gen_queries(rows, 500);
    let mut cost = vec![vec![Cost::default(); layouts.len()]; KINDS.len()];
    for q in &queries {
        let expect = oracle(q, rows);
        for (li, l) in layouts.iter().enumerate() {
            let mut m = Meter::default();
            let got = run(q, l.as_ref(), &mut m);
            assert_eq!(
                got,
                expect,
                "{} disagrees with the oracle on {:?}",
                l.name(),
                q
            );
            cost[q.kind()][li].add(&m);
        }
    }
    println!("\n500 random queries: all four layouts agree with the Vec<Row> oracle");
    println!(
        "\nTotal cost per query kind (pages touched / cache lines / bytes read), 83-84 queries each:"
    );
    println!(
        "{:<30} {:>22} {:>22} {:>22} {:>22}",
        "query", "NSM", "DSM", "PAX", "PAX+dict"
    );
    for (k, name) in KINDS.iter().enumerate() {
        let f = |c: &Cost| format!("{}/{}/{}", c.pages, c.lines, c.bytes);
        println!(
            "{:<30} {:>22} {:>22} {:>22} {:>22}",
            name,
            f(&cost[k][0]),
            f(&cost[k][1]),
            f(&cost[k][2]),
            f(&cost[k][3])
        );
    }
    Costs(cost)
}

/// The textbook winners: NSM for full-tuple point reads, DSM and PAX for column scans, dictionary PAX for equality.
pub fn check_winners(costs: &Costs) {
    let cost = &costs.0;

    let (nsm, dsm, pax, pxd) = (0, 1, 2, 3);
    let point = &cost[0];
    assert!(
        point[nsm].pages * NCOLS == point[dsm].pages,
        "DSM point read touches one page per column"
    );
    assert!(
        point[pax].pages == point[nsm].pages,
        "PAX keeps a tuple inside one page"
    );
    assert!(
        point[dsm].lines > 2 * point[nsm].lines,
        "tuple reconstruction costs cache lines in DSM"
    );
    let sum = &cost[2];
    assert!(
        sum[dsm].pages * 3 < sum[nsm].pages,
        "column scan reads far fewer pages in DSM"
    );
    assert!(
        sum[dsm].lines * 3 < sum[nsm].lines,
        "and far fewer cache lines"
    );
    assert!(
        sum[pax].lines * 3 < sum[nsm].lines,
        "PAX scans a column cache-friendly too"
    );
    assert!(
        sum[pax].pages > sum[dsm].pages * 2,
        "but PAX still reads every page of the table (IO)"
    );
    let fs = &cost[3];
    assert!(fs[dsm].lines < fs[nsm].lines && fs[pax].lines < fs[nsm].lines);
    assert!(
        fs[pxd].lines < fs[pax].lines,
        "equality on dictionary codes touches fewer lines than on strings"
    );
    assert!(
        fs[pxd].pages < fs[pax].pages,
        "and the compressed file has fewer pages to read"
    );
    let wide = &cost[4];
    println!(
        "\nwide scans (10% survive, all 5 columns rebuilt): DSM/NSM cache-line ratio {:.2} (NSM {} lines, DSM {} lines); the gap shrinks as selectivity and width grow",
        wide[dsm].lines as f64 / wide[nsm].lines as f64,
        wide[nsm].lines,
        wide[dsm].lines
    );
    assert!(
        wide[dsm].pages >= wide[nsm].pages / 2,
        "no free lunch: wide results make DSM read about as much as NSM"
    );
}

/// Late materialisation touches less than early everywhere a layout can skip columns.
pub fn check_materialisation(lab: &Lab) {
    let (rows, layouts) = (&lab.rows, &lab.layouts);

    println!("\nlate vs early materialisation: sum(price) where cat = 'books'");
    let all: Vec<usize> = (0..rows.len()).collect();
    let cols: Vec<usize> = (0..NCOLS).collect();
    let truth: i64 = rows
        .iter()
        .filter(|r| r.cat == "books")
        .map(|r| r.price)
        .sum();
    for l in layouts.iter() {
        let mut late = Meter::default();
        let ids = l.select(3, &Pred::EqStr("books".into()), &mut late);
        let s_late: i64 = l
            .project(&ids, &[2], &mut late)
            .iter()
            .map(|r| r[0].num())
            .sum();
        let mut early = Meter::default();
        let s_early: i64 = l
            .project(&all, &cols, &mut early)
            .iter()
            .filter(|r| r[3] == Val::S("books".into()))
            .map(|r| r[2].num())
            .sum();
        assert_eq!((s_late, s_early), (truth, truth));
        println!(
            "  {:<9} late: {:>5} pages {:>7} lines | early: {:>5} pages {:>7} lines",
            l.name(),
            late.pages.len(),
            late.lines.len(),
            early.pages.len(),
            early.lines.len()
        );
        // A row store reads whole rows either way, so late == early there; the layouts that can skip columns must gain.
        assert!(
            late.lines.len() <= early.lines.len(),
            "{}: late materialisation must not touch more",
            l.name()
        );
        assert!(
            l.name() == "NSM" || late.lines.len() * 2 < early.lines.len(),
            "{}: late materialisation should save a lot",
            l.name()
        );
    }
}

/// An equality filter on the dictionary codes reads a fraction of the bytes of one on the strings.
pub fn check_dictionary(lab: &Lab) {
    let layouts = &lab.layouts;
    let (pax, pxd) = (2, 3);

    let mut m_plain = Meter::default();
    let mut m_dict = Meter::default();
    let a = layouts[pax].select(3, &Pred::EqStr("pets".into()), &mut m_plain);
    let b = layouts[pxd].select(3, &Pred::EqStr("pets".into()), &mut m_dict);
    assert_eq!(a, b);
    let none = layouts[pxd].select(3, &Pred::EqStr("absent".into()), &mut Meter::default());
    assert!(none.is_empty());
    println!(
        "\nequality scan on cat: PAX reads {} bytes, PAX+dict {} bytes ({:.1}x less)",
        m_plain.bytes,
        m_dict.bytes,
        m_plain.bytes as f64 / m_dict.bytes as f64
    );
    assert!(m_dict.bytes * 3 < m_plain.bytes);
}
