//! The programs the checks run: a seeded generator of random stratifiable programs, and five worked programs
//! (transitive closure, same generation, points-to, access control, aggregates).

/// A xorshift64 generator: small, fast and the same on every machine.
pub(crate) struct Rng(u64);
impl Rng {
    /// A generator seeded with `seed` (which must not be 0).
    pub(crate) fn new(seed: u64) -> Rng {
        Rng(seed)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    pub(crate) fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    pub(crate) fn chance(&mut self, pct: u64) -> bool {
        self.below(100) < pct
    }
}
pub(crate) const DOM: u64 = 5;
pub(crate) fn gen_program(r: &mut Rng) -> (String, Vec<String>) {
    let mut s = String::new();
    for (e, arity) in [("e0", 2), ("e1", 2), ("e2", 1)] {
        for _ in 0..3 + r.below(8) {
            let args: Vec<String> = (0..arity).map(|_| r.below(DOM).to_string()).collect();
            s += &format!("{e}({}).\n", args.join(","));
        }
    }
    let nidb = 2 + r.below(3) as usize;
    let var = |r: &mut Rng| ["X", "Y", "Z"][r.below(3) as usize].to_string();
    for i in 0..nidb {
        if i == nidb - 1 && r.chance(30) {
            let src = if i > 0 && r.chance(50) {
                format!("q{}", r.below(i as u64))
            } else {
                "e0".to_string()
            };
            let kind = ["count", "min", "max", "sum"][r.below(4) as usize];
            s += &format!("q{i}(X, {kind}(Y)) :- {src}(X,Y).\n");
            continue;
        }
        for _ in 0..1 + r.below(2) {
            let mut body: Vec<String> = vec![];
            let mut pvars: Vec<String> = vec![];
            let mut used_self = false;
            for _ in 0..1 + r.below(3) {
                let mut cands: Vec<(String, usize)> =
                    vec![("e0".into(), 2), ("e1".into(), 2), ("e2".into(), 1)];
                cands.extend((0..i).map(|j| (format!("q{j}"), 2)));
                if !used_self && r.chance(45) {
                    cands = vec![(format!("q{i}"), 2)];
                    used_self = true;
                }
                let (p, ar) = cands[r.below(cands.len() as u64) as usize].clone();
                let args: Vec<String> = (0..ar)
                    .map(|_| {
                        if r.chance(12) {
                            r.below(DOM).to_string()
                        } else {
                            let v = var(r);
                            pvars.push(v.clone());
                            v
                        }
                    })
                    .collect();
                body.push(format!("{p}({})", args.join(",")));
            }
            let head: Vec<String> = (0..2).map(|_| var(r)).collect();
            for h in &head {
                if !pvars.contains(h) {
                    body.push(format!("e2({h})"));
                    pvars.push(h.clone());
                }
            }
            if r.chance(35) {
                let mut cands: Vec<(String, usize)> = vec![("e0".into(), 2), ("e2".into(), 1)];
                cands.extend((0..i).map(|j| (format!("q{j}"), 2)));
                let (p, ar) = cands[r.below(cands.len() as u64) as usize].clone();
                let args: Vec<String> = (0..ar)
                    .map(|_| pvars[r.below(pvars.len() as u64) as usize].clone())
                    .collect();
                body.push(format!("not {p}({})", args.join(",")));
            }
            if r.chance(30) {
                let (a, b) = (
                    pvars[r.below(pvars.len() as u64) as usize].clone(),
                    pvars[r.below(pvars.len() as u64) as usize].clone(),
                );
                body.push(format!("{a} != {b}"));
            }
            s += &format!("q{i}({}) :- {}.\n", head.join(","), body.join(", "));
        }
    }
    (s, (0..nidb).map(|i| format!("q{i}")).collect())
}

pub(crate) const TC: &str = "edge(1,2). edge(2,3). edge(3,4). edge(4,2). edge(5,6).
path(X,Y) :- edge(X,Y).
path(X,Z) :- path(X,Y), edge(Y,Z).";
pub(crate) const SG: &str = "par(bob,alice). par(carol,alice). par(dave,bob). par(erin,carol). par(frank,dave). par(gina,erin).
person(X) :- par(X,Y).  person(Y) :- par(X,Y).
sg(X,X) :- person(X).
sg(X,Y) :- par(X,XP), sg(XP,YP), par(Y,YP).";
pub(crate) const PTS: &str =
    "new(a,o1). new(b,o2). new(c,o3). assign(d,a). assign(e,d). store(b,f,a). load(g,b,f).
pts(V,O) :- new(V,O).
pts(V,O) :- assign(V,W), pts(W,O).
hpts(O1,F,O2) :- store(V,F,W), pts(V,O1), pts(W,O2).
pts(V,O2) :- load(V,W,F), pts(W,O1), hpts(O1,F,O2).";
pub(crate) const ACL: &str = "member(alice,eng). member(bob,ops). member(carol,eng).
sub(eng,staff). sub(ops,staff). sub(staff,all).
grant(all,wiki_read). grant(eng,repo_write). grant(ops,deploy). grant(staff,vpn).
deny(carol,repo_write).
in_group(U,G) :- member(U,G).
in_group(U,H) :- in_group(U,G), sub(G,H).
can(U,R) :- in_group(U,G), grant(G,R).
allowed(U,R) :- can(U,R), not deny(U,R).
n_allowed(U, count(R)) :- allowed(U,R).";
pub(crate) const PRICES: &str =
    "price(widget,acme,30). price(widget,bolt,25). price(gadget,acme,70). price(gadget,bolt,70).
cheapest(I, min(P)) :- price(I,S,P).
nsup(I, count(S)) :- price(I,S,P).
best(I,S) :- cheapest(I,P), price(I,S,P).";
