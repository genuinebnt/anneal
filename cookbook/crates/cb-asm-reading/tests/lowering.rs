//! What each instruction set does with the same Rust. The assembly is produced for every target whose standard library is
//! installed (`rustup target add aarch64-apple-darwin x86_64-pc-windows-msvc aarch64-unknown-linux-gnu`); a missing target
//! skips its checks with a message. These are facts about the compiler this crate was built with.

use asm_reading::{ALL, SOURCE, Target, available, compile, function, mnemonics};

struct Asm(String);

fn build(extra: &[&str]) -> Vec<(Target, Asm)> {
    let have = available();
    ALL.iter()
        .filter(|t| {
            let ok = have.contains(t);
            if !ok {
                eprintln!("skipped {}: standard library not installed", t.triple());
            }
            ok
        })
        .map(|&t| (t, Asm(compile(SOURCE, t, extra).unwrap())))
        .collect()
}

fn body(a: &Asm, name: &str) -> Vec<String> {
    function(&a.0, name).unwrap_or_else(|| panic!("no {name}"))
}

fn text(a: &Asm, name: &str) -> String {
    body(a, name).join("\n")
}

fn for_target(all: &[(Target, Asm)], t: Target) -> Option<&Asm> {
    all.iter().find(|x| x.0 == t).map(|x| &x.1)
}

fn mnemonics_of(a: &Asm, name: &str) -> Vec<String> {
    let b = body(a, name);
    mnemonics(&b).into_iter().map(String::from).collect()
}

#[test]
fn arguments_arrive_in_different_registers_on_each_abi() {
    let all = build(&[]);
    if let Some(a) = for_target(&all, Target::X86Linux) {
        assert_eq!(text(a, "k_add"), "leaq\t(%rdi,%rsi), %rax\nretq"); // System V: rdi, rsi
    }
    if let Some(a) = for_target(&all, Target::X86Windows) {
        assert_eq!(text(a, "k_add"), "leaq\t(%rcx,%rdx), %rax\nretq"); // Windows x64: rcx, rdx
    }
    for t in [Target::ArmLinux, Target::ArmApple] {
        if let Some(a) = for_target(&all, t) {
            assert_eq!(text(a, "k_add"), "add\tx0, x1, x0\nret"); // AArch64: x0, x1, result in x0; three-operand add
        }
    }
}

#[test]
fn windows_reserves_shadow_space_before_calling_out() {
    let all = build(&[]);
    let (Some(sysv), Some(win)) = (for_target(&all, Target::X86Linux), for_target(&all, Target::X86Windows)) else { return };
    // The indexing function must be able to call the panic helper. Windows x64 makes the caller reserve 32 bytes of
    // "shadow space" for the callee's register arguments, plus alignment: `subq $40, %rsp` in the prologue.
    assert!(body(win, "k_index_scaled")[0].starts_with("subq\t$40, %rsp"), "{:?}", body(win, "k_index_scaled"));
    // System V needs no shadow space: the fast path does not touch the stack at all.
    assert!(body(sysv, "k_index_scaled")[0].starts_with("cmpq"));
}

#[test]
fn scaled_addressing_and_the_bounds_check_look_different_but_do_the_same_work() {
    let all = build(&[]);
    if let Some(a) = for_target(&all, Target::X86Linux) {
        let b = body(a, "k_index_scaled");
        assert!(b[0].starts_with("cmpq") && b[1].starts_with("jae") && b[2].contains("(%rdi,%rdx,4)"), "{b:?}");
    }
    for t in [Target::ArmLinux, Target::ArmApple] {
        if let Some(a) = for_target(&all, t) {
            let b = body(a, "k_index_scaled");
            // `b.hs` is "branch if unsigned higher or same", the counterpart of `jae`.
            assert!(b[0].starts_with("cmp") && b[1].starts_with("b.hs") && b[2].contains("[x0, x2, lsl #2]"), "{b:?}");
        }
    }
}

#[test]
fn a_select_is_a_conditional_move_on_both_not_a_branch() {
    for (t, a) in build(&[]) {
        let m = mnemonics_of(&a, "k_max_branchy");
        let cmov = if t.is_arm() { "csel" } else { "cmov" };
        assert!(m.iter().any(|x| x.starts_with(cmov)), "{t:?} {m:?}");
        assert!(!m.iter().any(|x| x.starts_with('j') || x.starts_with("b.") || x == "b"), "{t:?} {m:?}");
    }
}

#[test]
fn a_128_bit_product_is_one_instruction_on_x86_and_two_on_arm() {
    for (t, a) in build(&[]) {
        let m = mnemonics_of(&a, "k_mul_wide");
        if t.is_arm() {
            assert!(m.contains(&"mul".to_string()) && m.contains(&"umulh".to_string()), "{m:?}"); // low half, high half
        } else {
            assert_eq!(m.iter().filter(|x| x.starts_with("mul")).count(), 1, "{m:?}"); // `mulq` writes rdx:rax
        }
    }
}

#[test]
fn population_count_needs_a_feature_on_x86_and_a_vector_detour_on_arm() {
    let base = build(&[]);
    if let Some(a) = for_target(&base, Target::X86Linux) {
        assert!(!text(a, "k_popcount").contains("popcnt"), "baseline x86-64 has no popcnt");
        assert!(body(a, "k_popcount").len() > 15, "so the compiler emulates it with shifts and masks");
    }
    let v2 = build(&["-C", "target-cpu=x86-64-v2"]);
    if let Some(a) = for_target(&v2, Target::X86Linux) {
        assert_eq!(body(a, "k_popcount").len(), 2); // popcntq + retq
        assert!(text(a, "k_popcount").contains("popcntq"));
    }
    for t in [Target::ArmLinux, Target::ArmApple] {
        if let Some(a) = for_target(&base, t) {
            let t = text(a, "k_popcount");
            assert!(t.contains("cnt") && t.contains("addv") && t.contains("fmov"), "{t}"); // through a vector register
        }
    }
}

#[test]
fn division_by_a_constant_is_a_multiply_everywhere() {
    for (t, a) in build(&[]) {
        let m = mnemonics_of(&a, "k_div_const");
        assert!(!m.iter().any(|x| x.starts_with("div") || x.starts_with("udiv")), "{t:?} {m:?}");
        assert!(m.iter().any(|x| x.starts_with("imul") || x.starts_with("umull") || x.starts_with("mul")), "{t:?} {m:?}");
    }
}

/// The part that matters most for concurrent code: how an `Ordering` becomes instructions. x86 is strongly ordered, so
/// acquire loads and release stores are ordinary moves and only `SeqCst` stores need a locked instruction. ARM
/// is weakly ordered, so the same source needs special load and store instructions.
#[test]
fn orderings_lower_to_plain_moves_on_x86_and_to_special_instructions_on_arm() {
    for (t, a) in &build(&[]) {
        let (relaxed, acquire, release, seqcst) = (text(a, "k_load_relaxed"), text(a, "k_load_acquire"), text(a, "k_store_release"), text(a, "k_store_seqcst"));
        match t {
            Target::X86Linux | Target::X86Windows => {
                assert_eq!(relaxed.lines().next(), acquire.lines().next(), "an acquire load is the same move as a relaxed load on x86");
                assert!(release.starts_with("movl"), "{release}");
                assert!(seqcst.starts_with("xchgl"), "a SeqCst store is an implicitly locked exchange: {seqcst}");
            }
            Target::ArmLinux => {
                assert!(relaxed.starts_with("ldr\t") && acquire.starts_with("ldar\t"), "{relaxed} / {acquire}");
                assert!(release.starts_with("stlr\t") && seqcst.starts_with("stlr\t"), "{release} / {seqcst}");
            }
            Target::ArmApple => {
                // Apple's cores support the weaker RCpc acquire (`ldapr`), which the compiler uses where Linux's baseline uses `ldar`.
                assert!(acquire.starts_with("ldapr\t"), "{acquire}");
                assert!(release.starts_with("stlr\t") && seqcst.starts_with("stlr\t"), "{release} / {seqcst}");
            }
        }
    }
}

#[test]
fn read_modify_write_lowers_to_a_locked_instruction_a_libcall_or_a_native_atomic() {
    for (t, a) in &build(&[]) {
        let (add, cas) = (text(a, "k_fetch_add"), text(a, "k_cas"));
        match t {
            Target::X86Linux | Target::X86Windows => assert!(add.contains("lock\t\txaddq") && cas.contains("lock\t\tcmpxchgl"), "{add} / {cas}"),
            // The Linux baseline cannot assume the LSE instructions, so it calls a helper that picks at run time.
            Target::ArmLinux => assert!(add.contains("__aarch64_ldadd8_relax") && cas.contains("__aarch64_cas4_acq_rel"), "{add} / {cas}"),
            Target::ArmApple => assert!(add.contains("ldadd") && cas.contains("casal"), "{add} / {cas}"),
        }
    }
    // The same Linux target with the feature on, and with outline atomics off (the load-exclusive and store-exclusive loop).
    if available().contains(&Target::ArmLinux) {
        let lse = compile(SOURCE, Target::ArmLinux, &["-C", "target-feature=+lse"]).unwrap();
        assert_eq!(function(&lse, "k_fetch_add").unwrap()[0].split_whitespace().next(), Some("ldadd"));
        assert!(function(&lse, "k_cas").unwrap().iter().any(|l| l.starts_with("casal")));
        let llsc = compile(SOURCE, Target::ArmLinux, &["-C", "target-feature=-outline-atomics"]).unwrap();
        let add = function(&llsc, "k_fetch_add").unwrap().join("\n");
        assert!(add.contains("ldxr") && add.contains("stxr") && add.contains("cbnz"), "{add}");
    }
}

#[test]
fn the_function_extractor_stops_at_the_end_on_every_target() {
    for (t, a) in build(&[]) {
        // The shortest function must not run into its neighbours, whichever way the target marks the end of a function.
        assert_eq!(body(&a, "k_load_relaxed").len(), 2, "{t:?}");
        assert!(body(&a, "k_sum").len() < 80, "{t:?}");
    }
}
