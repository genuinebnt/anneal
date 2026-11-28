//! The hand-written suite: programs with their exact expected output, or their exact error and stack trace, and
//! source with its exact compile-time diagnostics.

/// One hand-written program and what it must do.
pub struct Case {
    pub name: &'static str,
    pub src: &'static str,
    pub out: &'static str,
    pub err: Option<&'static str>,
    pub vm: bool, // does the bytecode back end support it (no classes)?
}
const fn ok(name: &'static str, src: &'static str, out: &'static str, vm: bool) -> Case {
    Case {
        name,
        src,
        out,
        err: None,
        vm,
    }
}
const fn fails(
    name: &'static str,
    src: &'static str,
    out: &'static str,
    err: &'static str,
    vm: bool,
) -> Case {
    Case {
        name,
        src,
        out,
        err: Some(err),
        vm,
    }
}

/// The hand-written programs: fib, closures, higher-order functions, sieve, sorts, a JSON printer, classes, mutual
/// recursion, the loop-closure capture rule, and exact run-time errors with their stack traces.
pub fn suite() -> Vec<Case> {
    vec![
        ok(
            "fib recursive",
            r##"fun fib(n) {
  if (n < 2) return n;
  return fib(n - 1) + fib(n - 2);
}
for (var i = 0; i < 10; i = i + 1) print(fib(i));
print(fib(20));"##,
            "0\n1\n1\n2\n3\n5\n8\n13\n21\n34\n6765\n",
            true,
        ),
        ok(
            "fib iterative",
            r##"fun fib(n) {
  var a = 0; var b = 1;
  for (var i = 0; i < n; i = i + 1) { var t = a + b; a = b; b = t; }
  return a;
}
print(fib(30)); print(fib(1));"##,
            "832040\n1\n",
            true,
        ),
        ok(
            "closure counter",
            r##"fun makeCounter() { var n = 0; fun inc() { n = n + 1; return n; } return inc; }
var a = makeCounter(); var b = makeCounter();
print(a()); print(a()); print(b()); print(a());"##,
            "1\n2\n1\n3\n",
            true,
        ),
        ok(
            "map/filter/reduce",
            r##"fun map(l, f) { var r = list(); for (var i = 0; i < len(l); i = i + 1) push(r, f(get(l, i))); return r; }
fun filter(l, p) { var r = list(); for (var i = 0; i < len(l); i = i + 1) { var x = get(l, i); if (p(x)) push(r, x); } return r; }
fun reduce(l, f, acc) { for (var i = 0; i < len(l); i = i + 1) acc = f(acc, get(l, i)); return acc; }
fun range(n) { var r = list(); for (var i = 1; i <= n; i = i + 1) push(r, i); return r; }
fun sq(x) { return x * x; }
fun even(x) { return x % 2 == 0; }
fun add(a, b) { return a + b; }
print(reduce(map(range(5), sq), add, 0));
print(len(filter(range(10), even)));
print(str(map(range(4), sq)));"##,
            "55\n5\n[1, 4, 9, 16]\n",
            true,
        ),
        ok(
            "sieve",
            r##"var n = 30; var sieve = list();
for (var i = 0; i <= n; i = i + 1) push(sieve, true);
for (var i = 2; i * i <= n; i = i + 1) {
  if (get(sieve, i)) { for (var j = i * i; j <= n; j = j + i) set(sieve, j, false); }
}
var out = "";
for (var i = 2; i <= n; i = i + 1) { if (get(sieve, i)) out = out + str(i) + " "; }
print(out);"##,
            "2 3 5 7 11 13 17 19 23 29 \n",
            true,
        ),
        ok(
            "string building and escapes",
            r##"var s = "";
for (var i = 1; i <= 5; i = i + 1) { s = s + str(i * i); if (i < 5) s = s + ","; }
print(s); print(len(s));
var esc = "tab\there \"quoted\" \\ done";
print(esc); print(len(esc));"##,
            "1,4,9,16,25\n11\ntab\there \"quoted\" \\ done\n24\n",
            true,
        ),
        ok(
            "class hierarchy and super",
            r##"class Animal {
  init(name) { this.name = name; }
  speak() { return this.name + " makes a sound"; }
  describe() { return "Animal:" + this.name; }
}
class Dog < Animal {
  init(name, breed) { super.init(name); this.breed = breed; }
  speak() { return super.speak() + " (woof)"; }
}
var d = Dog("Rex", "lab");
print(d.speak()); print(d.describe()); print(d.breed); print(d); print(Dog);
var m = d.speak; print(m());"##,
            "Rex makes a sound (woof)\nAnimal:Rex\nlab\nDog instance\n<class Dog>\nRex makes a sound (woof)\n",
            false,
        ),
        ok(
            "bubble sort and quicksort",
            r##"fun bubble(l) {
  var n = len(l);
  for (var i = 0; i < n; i = i + 1) {
    for (var j = 0; j + 1 < n - i; j = j + 1) {
      var a = get(l, j); var b = get(l, j + 1);
      if (a > b) { set(l, j, b); set(l, j + 1, a); }
    }
  }
  return l;
}
fun qsort(l) {
  if (len(l) < 2) return l;
  var p = get(l, 0); var lo = list(); var hi = list();
  for (var i = 1; i < len(l); i = i + 1) { var x = get(l, i); if (x < p) push(lo, x); else push(hi, x); }
  var r = qsort(lo); push(r, p);
  var h = qsort(hi);
  for (var i = 0; i < len(h); i = i + 1) push(r, get(h, i));
  return r;
}
var data = list();
push(data, 5); push(data, 2); push(data, 9); push(data, 1); push(data, 7); push(data, 3); push(data, 2);
print(str(qsort(data)));
print(str(bubble(data)));"##,
            "[1, 2, 2, 3, 5, 7, 9]\n[1, 2, 2, 3, 5, 7, 9]\n",
            true,
        ),
        ok(
            "tiny JSON printer",
            r##"fun json(v) {
  var t = type(v);
  if (t == "list") {
    var s = "[";
    for (var i = 0; i < len(v); i = i + 1) { if (i > 0) s = s + ","; s = s + json(get(v, i)); }
    return s + "]";
  }
  if (t == "string") return "\"" + v + "\"";
  return str(v);
}
var inner = list(); push(inner, 2); push(inner, 3.5);
var doc = list(); push(doc, 1); push(doc, "a\nb"); push(doc, inner); push(doc, list()); push(doc, true); push(doc, nil);
print(json(doc));"##,
            "[1,\"a\nb\",[2,3.5],[],true,nil]\n",
            true,
        ),
        ok(
            "mutual recursion",
            r##"fun isEven(n) { if (n == 0) return true; return isOdd(n - 1); }
fun isOdd(n) { if (n == 0) return false; return isEven(n - 1); }
print(isEven(10)); print(isOdd(7)); print(isEven(7));"##,
            "true\ntrue\nfalse\n",
            true,
        ),
        ok(
            "loop closure capture",
            r##"var fs = list(); var gs = list();
for (var i = 0; i < 3; i = i + 1) {
  var j = i;
  fun f() { return j; }
  fun g() { return i; }
  push(fs, f); push(gs, g);
}
for (var k = 0; k < 3; k = k + 1) print(str(get(fs, k)()) + "/" + str(get(gs, k)()));"##,
            "0/3\n1/3\n2/3\n",
            true,
        ),
        ok(
            "break and continue",
            r##"var s = 0;
for (var i = 0; i < 10; i = i + 1) { if (i % 2 == 0) continue; if (i > 7) break; s = s + i; }
print(s);
var w = 0; while (true) { w = w + 1; if (w >= 5) break; } print(w);
var c = 0; var n = 0; while (n < 6) { n = n + 1; if (n == 3) continue; c = c + n; } print(c);"##,
            "16\n5\n18\n",
            true,
        ),
        ok(
            "natives and types",
            r##"print(type(nil)); print(type(true)); print(type(1)); print(type("s")); print(type(print)); print(type(list()));
fun f() {} print(type(f));
print(num("12") + 1); print(num("x")); print(len("héllo")); print(str(1.5) + "!");
assert(1 < 2, "ok"); print("assert ok");"##,
            "nil\nbool\nnumber\nstring\nnative\nlist\nfunction\n13\nnil\n5\n1.5!\nassert ok\n",
            true,
        ),
        ok(
            "short circuit",
            r##"var calls = 0;
fun boom() { calls = calls + 1; return true; }
print(false and boom()); print(true or boom()); print(nil or "default"); print(1 and 2); print(calls);
print(true and boom()); print(calls);"##,
            "false\ntrue\ndefault\n2\n0\ntrue\n1\n",
            true,
        ),
        ok(
            "static scoping (resolver)",
            r##"var a = "global";
{ fun show() { print(a); } show(); var a = "local"; show(); print(a); }"##,
            "global\nglobal\nlocal\n",
            true,
        ),
        ok(
            "bound methods, init, chains",
            r##"class Counter { init() { this.n = 0; } inc() { this.n = this.n + 1; return this; } get() { return this.n; } }
var c = Counter(); c.inc().inc().inc(); print(c.get());
var f = c.inc; f(); print(c.n);
print(c.init() == c);
class A { m() { return "A"; } }
class B < A { m() { return "B>" + super.m(); } }
class C < B { m() { return "C>" + super.m(); } }
print(C().m()); print(type(C)); print(type(C()));"##,
            "3\n4\ntrue\nC>B>A\nclass\ninstance\n",
            false,
        ),
        ok(
            "nested comments",
            "/* a /* nested */ still comment */ print(1); // trailing\n/* multi\nline */ print(2);",
            "1\n2\n",
            true,
        ),
        ok(
            "recursion depth 300",
            "fun sum(n) { if (n == 0) return 0; return n + sum(n - 1); } print(sum(300));",
            "45150\n",
            true,
        ),
        // ---- runtime errors: exact message + stack trace ----
        fails(
            "undefined variable",
            "print(1);\nprint(x);",
            "1\n",
            "Undefined variable 'x'.\n[line 2] in script",
            true,
        ),
        fails(
            "wrong arity",
            "fun f(a, b) {}\nf(1);",
            "",
            "Expected 2 arguments but got 1.\n[line 2] in script",
            true,
        ),
        fails(
            "call a non-function",
            "var x = 3;\nx();",
            "",
            "Can only call functions and classes.\n[line 2] in script",
            true,
        ),
        fails(
            "trace through frames",
            "fun inner() {\n  return missing;\n}\nfun outer() {\n  return inner();\n}\nouter();",
            "",
            "Undefined variable 'missing'.\n[line 2] in inner()\n[line 5] in outer()\n[line 7] in script",
            true,
        ),
        fails(
            "operand types",
            "print(1 + \"a\");",
            "",
            "Operands must be two numbers or two strings.\n[line 1] in script",
            true,
        ),
        fails(
            "negate a string",
            "print(-\"x\");",
            "",
            "Operand must be a number.\n[line 1] in script",
            true,
        ),
        fails(
            "compare number and string",
            "print(1 < \"a\");",
            "",
            "Operands must be numbers.\n[line 1] in script",
            true,
        ),
        fails(
            "division by zero",
            "var z = 0;\nprint(10 / z);",
            "",
            "Division by zero.\n[line 2] in script",
            true,
        ),
        fails(
            "assert failure",
            "assert(1 == 2, \"math\");",
            "",
            "Assertion failed: math\n[line 1] in script",
            true,
        ),
        fails(
            "list index",
            "var l = list();\nprint(get(l, 0));",
            "",
            "Index out of range.\n[line 2] in script",
            true,
        ),
        fails(
            "native arity",
            "len();",
            "",
            "Expected 1 arguments but got 0.\n[line 1] in script",
            true,
        ),
        fails(
            "assign to undefined global",
            "x = 1;",
            "",
            "Undefined variable 'x'.\n[line 1] in script",
            true,
        ),
        fails(
            "property on non-instance",
            "var x = 1;\nprint(x.y);",
            "",
            "Only instances have properties.\n[line 2] in script",
            false,
        ),
        fails(
            "undefined property",
            "class A {}\nprint(A().z);",
            "",
            "Undefined property 'z'.\n[line 2] in script",
            false,
        ),
        fails(
            "superclass not a class",
            "var A = 1;\nclass B < A {}",
            "",
            "Superclass must be a class.\n[line 2] in script",
            false,
        ),
        fails(
            "class constructor arity",
            "class A { init(x) {} }\nA();",
            "",
            "Expected 1 arguments but got 0.\n[line 2] in script",
            false,
        ),
    ]
}

/// (source, expected diagnostics as one-liners). Errors are found statically: nothing runs.
pub fn compile_error_cases() -> Vec<(&'static str, Vec<&'static str>)> {
    vec![
        (
            "{ var a = a; }",
            vec!["[line 1:11] Error at 'a': Can't read local variable in its own initializer."],
        ),
        (
            "return 1;",
            vec!["[line 1:1] Error at 'return': Can't return from top-level code."],
        ),
        (
            "print(this);",
            vec!["[line 1:7] Error at 'this': Can't use 'this' outside of a class."],
        ),
        (
            "{ var a = 1; var a = 2; }",
            vec!["[line 1:18] Error at 'a': Already a variable with this name in this scope."],
        ),
        (
            "break;",
            vec!["[line 1:1] Error at 'break': Can't use 'break' outside of a loop."],
        ),
        (
            "fun f() { break; }\nwhile (true) { f(); break; }",
            vec!["[line 1:11] Error at 'break': Can't use 'break' outside of a loop."],
        ),
        (
            "1 + 2 = 3;",
            vec!["[line 1:7] Error at '=': Invalid assignment target."],
        ),
        (
            "class A < A {}",
            vec!["[line 1:11] Error at 'A': A class can't inherit from itself."],
        ),
        (
            "super.x();",
            vec!["[line 1:1] Error at 'super': Can't use 'super' outside of a class."],
        ),
        (
            "class A { m() { return super.m(); } }",
            vec!["[line 1:24] Error at 'super': Can't use 'super' in a class with no superclass."],
        ),
        (
            "class A { init() { return 1; } }",
            vec!["[line 1:20] Error at 'return': Can't return a value from an initializer."],
        ),
        (
            "/* open",
            vec!["[line 1:1] Error: Unterminated block comment."],
        ),
        (
            "var $x = 1;",
            vec!["[line 1:5] Error: Unexpected character '$'."],
        ),
        // panic-mode recovery: three independent syntax errors are all reported in one run
        (
            "var = 1;\nprint(;\nfun (){}\nprint(2);",
            vec![
                "[line 1:5] Error at '=': Expect variable name.",
                "[line 2:7] Error at ';': Expect expression.",
                "[line 3:5] Error at '(': Expect function name.",
            ],
        ),
    ]
}
