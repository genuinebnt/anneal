//! HIR -> MIR: monomorphisation plus control-flow lowering.
//!
//! Monomorphisation is a memoised worklist: starting from `main`, every use of
//! a generic function with concrete type arguments requests an *instance*
//! `(DefId, [Ty])`; each distinct instance is lowered exactly once with the
//! generic parameters substituted. Polymorphic recursion (`f<T>` calling
//! `f<[T]>`) would never terminate, so instance count and type depth are
//! bounded and exceeding the bound is a [`LowerError`].
//!
//! Lowering invariants: while lowering, `cur == None` means "the current point
//! is unreachable" (after `return`, `break`, `panic`, ...). Emitting then does
//! nothing, so dead code never reaches the MIR.

use super::*;
use crate::sema::hir::*;
use crate::sema::types::Name;
use std::collections::{HashSet, VecDeque};

// Reading order: this file (the worklist), builders, expr, control, places, matching.
// Each child file adds its own `impl FnLower` block.
mod builders; // CFG building steps, evaluation order
mod control; // short-circuit, if, blocks and let
mod expr; // the expression dispatcher, calls and built-ins
mod matching; // patterns and match
mod places; // places and assignment

#[derive(Debug, Clone)]
pub struct LowerError {
    pub message: String,
}

impl std::fmt::Display for LowerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "lowering error: {}", self.message)
    }
}

const MAX_INSTANCES: usize = 4000;
const MAX_TYPE_DEPTH: usize = 24;

fn ty_depth(t: &Ty) -> usize {
    let mut d = 0;
    t.map_children(&mut |c| {
        d = d.max(ty_depth(c));
        c.clone()
    });
    d + 1
}

type Key = (DefId, Vec<Ty>);

struct Cx<'p> {
    prog: &'p Program,
    funcs: Vec<Option<Func>>,
    ids: HashMap<Key, FuncId>,
    queue: VecDeque<(FuncId, Key, bool)>,
    err: Option<String>,
}

impl<'p> Cx<'p> {
    fn instance(&mut self, def: DefId, args: Vec<Ty>, is_const: bool) -> FuncId {
        let key = (def, args);
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        if self.funcs.len() >= MAX_INSTANCES || key.1.iter().any(|t| ty_depth(t) > MAX_TYPE_DEPTH) {
            let name = &self.prog.def(def).name;
            self.err.get_or_insert(format!(
                "polymorphic recursion: instantiating `{name}` never reaches a fixed point (more than {MAX_INSTANCES} instances or a type nested deeper than {MAX_TYPE_DEPTH})"
            ));
            return 0;
        }
        let id = self.funcs.len() as FuncId;
        self.funcs.push(None);
        self.ids.insert(key.clone(), id);
        self.queue.push_back((id, key, is_const));
        id
    }
}

/// Lower a checked program to MIR, monomorphising from `main`.
pub fn lower(prog: &Program) -> Result<MirProgram, LowerError> {
    let main = prog.main.ok_or_else(|| LowerError {
        message: "no `main` function".into(),
    })?;
    let mut cx = Cx {
        prog,
        funcs: Vec::new(),
        ids: HashMap::new(),
        queue: VecDeque::new(),
        err: None,
    };
    let main_id = cx.instance(main, vec![], false);
    while let Some((id, key, is_const)) = cx.queue.pop_front() {
        let f = FnLower::lower(&mut cx, &key, is_const);
        cx.funcs[id as usize] = Some(f);
        if let Some(message) = cx.err.take() {
            return Err(LowerError { message });
        }
    }
    let mut per_def: HashMap<DefId, usize> = HashMap::new();
    for (d, _) in cx.ids.keys() {
        if prog.fn_by_def(*d).is_some_and(|f| !f.generics.is_empty()) {
            *per_def.entry(*d).or_default() += 1;
        }
    }
    let mut generic_instances: Vec<(String, usize)> = per_def
        .into_iter()
        .map(|(d, n)| (prog.def(d).name.clone(), n))
        .collect();
    generic_instances.sort();
    let funcs: Vec<Func> = cx
        .funcs
        .into_iter()
        .map(|f| f.expect("every queued instance is lowered"))
        .collect();
    let types = TypeEnv {
        structs: prog.structs.iter().map(|s| (s.def, s.clone())).collect(),
        enums: prog.enums.iter().map(|e| (e.def, e.clone())).collect(),
    };
    let stats = MonoStats {
        generic_instances,
        total_instances: funcs.len(),
    };
    let mut mp = MirProgram {
        funcs,
        main: main_id,
        types,
        stats,
    };
    for f in &mut mp.funcs {
        crate::opt::cfg::remove_unreachable(f);
    }
    Ok(mp)
}

struct LoopCtx {
    brk: BlockId,
    cont: BlockId,
    res: Option<LocalId>,
}

struct FnLower<'a, 'p> {
    cx: &'a mut Cx<'p>,
    map: Vec<(Name, Ty)>,
    f: Func,
    cur: Option<BlockId>,
    locals: HashMap<DefId, LocalId>,
    loops: Vec<LoopCtx>,
    /// Temporaries assigned on several paths (join results); never forwarded.
    multi: HashSet<LocalId>,
    /// Span of the expression being lowered; stamped on every emitted statement.
    span: Span,
}

impl<'a, 'p> FnLower<'a, 'p> {
    fn lower(cx: &'a mut Cx<'p>, key: &Key, is_const: bool) -> Func {
        let prog = cx.prog;
        let (def, args) = (key.0, &key.1);
        let (name, generics, params, ret, body): (&str, &[Name], &[DefId], &Ty, &HirExpr) =
            if is_const {
                let c = prog.const_by_def(def).expect("const instance");
                (&c.name, &[], &[], &c.ty, &c.body)
            } else {
                let f = prog.fn_by_def(def).expect("function instance");
                (&f.name, &f.generics, &f.params, &f.ret, &f.body)
            };
        let map: Vec<(Name, Ty)> = generics.iter().cloned().zip(args.iter().cloned()).collect();
        let inst_name = if args.is_empty() {
            name.to_string()
        } else {
            format!(
                "{name}<{}>",
                args.iter()
                    .map(|t| t.to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        let ret = ret.subst(&map);
        let f = Func {
            name: name.to_string(),
            inst_name,
            params: params.len(),
            locals: Vec::new(),
            blocks: vec![Block::new(vec![], Terminator::Unreachable)],
            ret,
            scopes: vec![Scope {
                name: name.to_string(),
                parent: None,
                call_site: Span::default(),
            }],
            is_const,
            ssa: false,
        };
        let mut l = FnLower {
            cx,
            map,
            f,
            cur: Some(0),
            locals: HashMap::new(),
            loops: Vec::new(),
            multi: HashSet::new(),
            span: Span::default(),
        };
        for p in params {
            l.local_of(*p);
        }
        let v = l.expr(body);
        l.set_term(Terminator::Return(v));
        l.f
    }
}

#[cfg(test)]
mod tests {
    use super::lower;
    use crate::mir::{MirProgram, Terminator};

    fn lowered(src: &str) -> MirProgram {
        let an = crate::analyze(src, &Default::default());
        assert!(!an.has_errors(), "{:?}", an.diagnostics);
        lower(&an.hir).expect("the program lowers")
    }

    #[test]
    fn code_after_return_never_reaches_the_mir() {
        let live = lowered("fn main() { println(\"after\"); }").to_string();
        assert!(live.contains("\"after\""), "{live}");
        let dead = lowered("fn main() { return; println(\"after\"); }").to_string();
        assert!(!dead.contains("\"after\""), "{dead}");
    }

    #[test]
    fn compound_assignment_evaluates_the_index_once() {
        let mp = lowered(
            "fn idx() -> int { println(\"i\"); 0 }\n\
             fn main() { let mut a = [1]; a[idx()] += 1; println(to_str(a[0])); }",
        );
        let main = &mp.funcs[mp.main as usize];
        let calls = main
            .blocks
            .iter()
            .filter(|b| matches!(b.term, Terminator::Call { .. }))
            .count();
        assert_eq!(calls, 1, "{main}");
    }
}
