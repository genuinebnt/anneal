//! The resolver: a static pass over the AST. It computes for every variable use how many scopes up it lives (so
//! closures capture the RIGHT variable, not whatever shadows it later), and reports use-before-define in an own
//! initialiser, duplicate locals, `return` outside a function, `this`/`super` outside a class and `break` outside a
//! loop. Unused locals become WARNINGS.

use std::collections::HashMap;
use std::rc::Rc;

use crate::ast::{ClassDecl, Expr, FnKind, FunDecl, Name, Stmt};
use crate::errors::{At, Diag, Span};

struct VarInfo {
    defined: bool,
    used: bool,
    span: Span,
    warn: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum ClassKind {
    None,
    Class,
    Subclass,
}
pub(crate) struct Resolver {
    scopes: Vec<HashMap<Rc<str>, VarInfo>>,
    func: FnKind,
    class: ClassKind,
    loops: usize,
    pub(crate) diags: Vec<Diag>,
}

impl Resolver {
    pub(crate) fn new() -> Resolver {
        Resolver {
            scopes: vec![],
            func: FnKind::None,
            class: ClassKind::None,
            loops: 0,
            diags: vec![],
        }
    }
    fn error(&mut self, span: Span, msg: &str) {
        self.diags.push(Diag::error(span, At::Token, msg));
    }
    fn begin(&mut self) {
        self.scopes.push(HashMap::new());
    }
    fn end(&mut self) {
        if let Some(scope) = self.scopes.pop() {
            for (_, v) in scope {
                if v.warn && !v.used {
                    self.diags.push(Diag {
                        span: v.span,
                        at: At::Token,
                        msg: "Local variable is never used.".into(),
                        warn: true,
                    });
                }
            }
        }
    }
    /// Declare (not yet usable): reading the name now means "in its own initialiser".
    fn declare(&mut self, n: &Name, warn: bool) {
        let dup = match self.scopes.last_mut() {
            None => return, // globals are not tracked statically
            Some(s) => s
                .insert(
                    n.name.clone(),
                    VarInfo {
                        defined: false,
                        used: false,
                        span: n.span,
                        warn,
                    },
                )
                .is_some(),
        };
        n.depth.set(Some(0)); // marks "this declaration is a local" for the interpreters
        if dup {
            self.error(n.span, "Already a variable with this name in this scope.");
        }
    }
    fn define(&mut self, n: &Name) {
        if let Some(v) = self.scopes.last_mut().and_then(|s| s.get_mut(&n.name)) {
            v.defined = true;
        }
    }
    fn in_own_initializer(&self, n: &Name) -> bool {
        self.scopes
            .last()
            .and_then(|s| s.get(&n.name))
            .is_some_and(|v| !v.defined)
    }
    /// Distance = how many scopes to walk up at runtime; no hit = global.
    fn local(&mut self, n: &Name, mark_used: bool) {
        let len = self.scopes.len();
        for (i, s) in self.scopes.iter_mut().enumerate().rev() {
            if let Some(v) = s.get_mut(&n.name) {
                v.used |= mark_used;
                n.depth.set(Some(len - 1 - i));
                return;
            }
        }
        n.depth.set(None);
    }

    pub(crate) fn stmts(&mut self, ss: &[Stmt]) {
        for s in ss {
            self.stmt(s);
        }
    }
    fn stmt(&mut self, s: &Stmt) {
        match s {
            Stmt::Expr(e) => self.expr(e),
            Stmt::Var(n, init) => {
                self.declare(n, true);
                if let Some(e) = init {
                    self.expr(e);
                }
                self.define(n);
            }
            Stmt::Block(ss) => {
                self.begin();
                self.stmts(ss);
                self.end();
            }
            Stmt::If(c, t, e) => {
                self.expr(c);
                self.stmt(t);
                if let Some(e) = e {
                    self.stmt(e);
                }
            }
            Stmt::While(c, body, incr) => {
                self.expr(c);
                self.loops += 1;
                self.stmt(body);
                if let Some(i) = incr {
                    self.expr(i);
                }
                self.loops -= 1;
            }
            Stmt::Break(sp) | Stmt::Continue(sp) => {
                if self.loops == 0 {
                    let kw = if matches!(s, Stmt::Break(_)) {
                        "break"
                    } else {
                        "continue"
                    };
                    self.error(*sp, &format!("Can't use '{kw}' outside of a loop."));
                }
            }
            Stmt::Return(sp, value) => {
                if self.func == FnKind::None {
                    self.error(*sp, "Can't return from top-level code.");
                }
                if let Some(v) = value {
                    if self.func == FnKind::Initializer {
                        self.error(*sp, "Can't return a value from an initializer.");
                    }
                    self.expr(v);
                }
            }
            Stmt::Fun(d) => {
                self.declare(&d.name, false);
                self.define(&d.name);
                self.function(d);
            }
            Stmt::Class(c) => self.class(c),
        }
    }
    fn function(&mut self, d: &FunDecl) {
        let (saved_fn, saved_loops) = (self.func, self.loops);
        (self.func, self.loops) = (d.kind, 0); // `break` cannot cross a function boundary
        self.begin();
        for p in &d.params {
            self.declare(p, false);
            self.define(p);
        }
        self.stmts(&d.body);
        self.end();
        (self.func, self.loops) = (saved_fn, saved_loops);
    }
    fn class(&mut self, c: &ClassDecl) {
        let saved = self.class;
        self.class = ClassKind::Class;
        self.declare(&c.name, false);
        self.define(&c.name);
        if let Some(sup) = &c.superclass {
            if sup.name == c.name.name {
                self.error(sup.span, "A class can't inherit from itself.");
            }
            self.class = ClassKind::Subclass;
            self.local(sup, true);
            self.begin();
            self.implicit("super");
        }
        self.begin();
        self.implicit("this");
        for m in &c.methods {
            self.function(m);
        }
        self.end();
        if c.superclass.is_some() {
            self.end();
        }
        self.class = saved;
    }
    /// `this` / `super` live in synthetic scopes that mirror the environments the interpreter creates when binding methods.
    fn implicit(&mut self, name: &str) {
        let info = VarInfo {
            defined: true,
            used: true,
            span: Span::default(),
            warn: false,
        };
        if let Some(s) = self.scopes.last_mut() {
            s.insert(Rc::from(name), info);
        }
    }
    fn expr(&mut self, e: &Expr) {
        match e {
            Expr::Nil | Expr::Bool(_) | Expr::Num(_) | Expr::Str(_) => {}
            Expr::Var(n) => {
                if self.in_own_initializer(n) {
                    self.error(n.span, "Can't read local variable in its own initializer.");
                }
                self.local(n, true);
            }
            Expr::Assign(n, v) => {
                self.expr(v);
                // The tree-walker has no slot for it yet and the VM would take it for a global.
                if self.in_own_initializer(n) {
                    self.error(
                        n.span,
                        "Can't assign to local variable in its own initializer.",
                    );
                }
                self.local(n, false); // writing does not count as using
            }
            Expr::Unary(_, x, _) => self.expr(x),
            Expr::Binary(l, _, r, _) | Expr::Logical(l, _, r) => {
                self.expr(l);
                self.expr(r);
            }
            Expr::Call(c, args, _) => {
                self.expr(c);
                args.iter().for_each(|a| self.expr(a));
            }
            Expr::Get(o, _, _) => self.expr(o),
            Expr::Set(o, _, v, _) => {
                self.expr(v);
                self.expr(o);
            }
            Expr::This(n) => {
                if self.class == ClassKind::None {
                    self.error(n.span, "Can't use 'this' outside of a class.");
                } else {
                    self.local(n, true);
                }
            }
            Expr::Super(n, _, _) => match self.class {
                ClassKind::None => self.error(n.span, "Can't use 'super' outside of a class."),
                ClassKind::Class => {
                    self.error(n.span, "Can't use 'super' in a class with no superclass.")
                }
                ClassKind::Subclass => self.local(n, true),
            },
        }
    }
}
