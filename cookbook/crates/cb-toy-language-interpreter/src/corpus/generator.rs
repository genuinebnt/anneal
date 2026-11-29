//! Random programs for differential testing (tree-walk vs bytecode): seeded, valid by construction, without
//! classes, and always terminating (loop counters are never assigned).

use std::fmt::Write as _;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() >> 11) as usize % n
    }
}

#[derive(Default)]
struct Scope {
    vars: Vec<String>, // assignable numeric variables
    ro: Vec<String>,   // loop counters: readable, never assigned (keeps loops terminating)
    funcs: Vec<(String, usize)>,
}
struct Gen {
    r: Rng,
    scopes: Vec<Scope>,
    n: usize,
    out: String,
}

impl Gen {
    fn fresh(&mut self, p: &str) -> String {
        self.n += 1;
        format!("{p}{}", self.n)
    }
    fn readable(&self) -> Vec<String> {
        self.scopes
            .iter()
            .flat_map(|s| s.vars.iter().chain(&s.ro))
            .cloned()
            .collect()
    }
    fn assignable(&self) -> Vec<String> {
        self.scopes
            .iter()
            .flat_map(|s| s.vars.iter())
            .cloned()
            .collect()
    }
    fn funcs(&self) -> Vec<(String, usize)> {
        self.scopes
            .iter()
            .flat_map(|s| s.funcs.iter())
            .cloned()
            .collect()
    }
    fn num(&mut self, d: u32) -> String {
        let vars = self.readable();
        let leaf = |g: &mut Gen| {
            if !vars.is_empty() && g.r.below(3) > 0 {
                vars[g.r.below(vars.len())].clone()
            } else {
                ["0", "1", "2", "3", "7", "2.5", "10"][g.r.below(7)].to_string()
            }
        };
        if d == 0 {
            return leaf(self);
        }
        match self.r.below(10) {
            0..=3 => {
                let (a, b) = (self.num(d - 1), self.num(d - 1));
                format!("({a} {} {b})", ["+", "-", "*"][self.r.below(3)])
            }
            4 => {
                let a = self.num(d - 1);
                // mostly a literal divisor; sometimes a computed one, which can be zero and exercise the error path
                let div = if self.r.below(4) == 0 {
                    self.num(d - 1)
                } else {
                    (1 + self.r.below(4)).to_string()
                };
                format!("({a} {} {div})", ["/", "%"][self.r.below(2)])
            }
            5 => match self.funcs() {
                fs if !fs.is_empty() => {
                    let (name, arity) = fs[self.r.below(fs.len())].clone();
                    let args: Vec<String> = (0..arity).map(|_| self.num(d - 1)).collect();
                    format!("{name}({})", args.join(", "))
                }
                _ => leaf(self),
            },
            6 => {
                let (c, a, b) = (self.cond(d - 1), self.num(d - 1), self.num(d - 1));
                format!("({c} and {a} or {b})") // numbers are truthy, so this is a ternary
            }
            7 => format!("(-{})", self.num(d - 1)),
            _ => leaf(self),
        }
    }
    fn cond(&mut self, d: u32) -> String {
        match if d == 0 { 0 } else { self.r.below(5) } {
            0..=2 => {
                let (a, b) = (self.num(d.saturating_sub(1)), self.num(d.saturating_sub(1)));
                format!(
                    "({a} {} {b})",
                    ["<", "<=", ">", ">=", "==", "!="][self.r.below(6)]
                )
            }
            3 => {
                let (a, b) = (self.cond(d - 1), self.cond(d - 1));
                format!("({a} {} {b})", ["and", "or"][self.r.below(2)])
            }
            _ => format!("(!{})", self.cond(d - 1)),
        }
    }
    fn block(&mut self, n: usize, d: u32, in_loop: bool, ro: &[String], vars: &[String]) {
        self.out.push_str("{\n");
        self.scopes.push(Scope {
            vars: vars.to_vec(),
            ro: ro.to_vec(),
            funcs: vec![],
        });
        for _ in 0..1 + self.r.below(n) {
            self.stmt(d, in_loop);
        }
        self.scopes.pop();
        self.out.push_str("}\n");
    }
    fn stmt(&mut self, d: u32, in_loop: bool) {
        let k = if in_loop && self.r.below(9) == 0 {
            99
        } else if d == 0 {
            self.r.below(7)
        } else {
            self.r.below(14)
        };
        match k {
            0..=2 => {
                let (e, v) = (self.num(2), self.fresh("v"));
                let _ = writeln!(self.out, "var {v} = {e};");
                if let Some(s) = self.scopes.last_mut() {
                    s.vars.push(v);
                }
            }
            3 | 4 if !self.assignable().is_empty() => {
                let vs = self.assignable();
                let v = vs[self.r.below(vs.len())].clone();
                let e = self.num(2);
                let _ = writeln!(self.out, "{v} = {e};");
            }
            3..=6 => match self.r.below(3) {
                0 => {
                    let e = self.num(3);
                    let _ = writeln!(self.out, "print({e});");
                }
                1 => {
                    let c = self.cond(2);
                    let _ = writeln!(self.out, "print({c});");
                }
                _ => {
                    let e = self.num(2);
                    let _ = writeln!(self.out, "print(\"s\" + str({e}));");
                }
            },
            7 => {
                let c = self.cond(2);
                let _ = writeln!(self.out, "if {c} ");
                self.block(2, d - 1, in_loop, &[], &[]);
                if self.r.below(2) == 0 {
                    self.out.push_str("else ");
                    self.block(2, d - 1, in_loop, &[], &[]);
                }
            }
            8 => self.block(3, d - 1, in_loop, &[], &[]),
            9 => {
                let (i, bound) = (self.fresh("i"), 1 + self.r.below(5));
                let _ = writeln!(self.out, "for (var {i} = 0; {i} < {bound}; {i} = {i} + 1)");
                self.block(3, d - 1, true, &[i], &[]);
            }
            10 => {
                let (w, bound) = (self.fresh("w"), 1 + self.r.below(5));
                let _ = writeln!(self.out, "var {w} = 0;");
                let _ = writeln!(self.out, "while ({w} < {bound})");
                // the counter is bumped FIRST so `continue` can never skip it
                self.out.push_str(&format!("{{\n{w} = {w} + 1;\n"));
                self.scopes.push(Scope {
                    vars: vec![],
                    ro: vec![w.clone()],
                    funcs: vec![],
                });
                for _ in 0..1 + self.r.below(3) {
                    self.stmt(d - 1, true);
                }
                self.scopes.pop();
                self.out.push_str("}\n");
            }
            11 => {
                let (name, arity) = (self.fresh("f"), self.r.below(3));
                let params: Vec<String> = (0..arity).map(|_| self.fresh("p")).collect();
                let _ = writeln!(self.out, "fun {name}({}) {{", params.join(", "));
                self.scopes.push(Scope {
                    vars: params,
                    ro: vec![],
                    funcs: vec![],
                });
                for _ in 0..self.r.below(3) {
                    self.stmt(d - 1, false);
                }
                if self.r.below(3) == 0 {
                    let (c, e) = (self.cond(1), self.num(1));
                    let _ = writeln!(self.out, "if {c} return {e};");
                }
                let e = self.num(2);
                let _ = writeln!(self.out, "return {e};\n}}");
                self.scopes.pop();
                if let Some(s) = self.scopes.last_mut() {
                    s.funcs.push((name, arity));
                }
            }
            12 => {
                let (mk, g, step) = (self.fresh("mk"), self.fresh("g"), self.r.below(4) + 1);
                let _ = writeln!(
                    self.out,
                    "fun {mk}() {{ var c = 0; fun inc() {{ c = c + {step}; return c; }} return inc; }}"
                );
                let _ = writeln!(
                    self.out,
                    "var {g} = {mk}(); print({g}()); print({g}()); print({g}());"
                );
            }
            99 => {
                let c = self.cond(1);
                let kw = if self.r.below(2) == 0 {
                    "break"
                } else {
                    "continue"
                };
                let _ = writeln!(self.out, "if {c} {kw};");
            }
            _ => {
                let (l, a, b) = (self.fresh("L"), self.num(1), self.num(1));
                let _ = writeln!(
                    self.out,
                    "var {l} = list(); push({l}, {a}); push({l}, {b}); print(len({l})); print(get({l}, 1)); print(str({l}));"
                );
            }
        }
    }
}

/// A random program for `seed`: the same seed always gives the same program.
pub fn gen_program(seed: u64) -> String {
    let mut g = Gen {
        r: Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1),
        scopes: vec![Scope::default()],
        n: 0,
        out: String::new(),
    };
    for _ in 0..4 + g.r.below(6) {
        g.stmt(3, false);
    }
    g.out
}
