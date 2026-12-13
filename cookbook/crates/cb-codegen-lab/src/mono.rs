//! Monomorphization: one copy of a generic function per type it is used with.
//!
//! `fn read<T: AsRef<[u8]>>(data: T)` called with `&str`, `String`, `Vec<u8>`, `[u8; 2]`, `&[u8]` and `Box<[u8]>` is six
//! functions in the binary. If the body is large and does not depend on `T`, five of the six are waste: more code to
//! compile, more to load, more instruction-cache pressure.
//!
//! The standard library solves it with the **inner-function trick**: the generic outer function does only the
//! conversion that depends on `T` and passes a concrete type to a nested non-generic function, which is compiled once.

include!("../snippets/mono.rs");

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symbol_sizes;
    use perf_measure::asm::{Options, compile};

    #[test]
    fn both_forms_compute_the_same_hash_for_every_type() {
        assert_eq!(all_bloated(), all_inner());
        assert_eq!(all_bloated(), all_never());
        assert_eq!(read_bloated("hello\nworld"), read_inner("hello\nworld"));
        assert_eq!(read_bloated(Vec::<u8>::new()), read_inner(Vec::<u8>::new()));
        assert_eq!(read_bloated(String::from("hello")), read_bloated(b"hello"));
    }

    #[test]
    fn the_inner_function_trick_needs_inline_never_to_survive_the_optimizer() {
        let asm = compile(include_str!("../snippets/mono.rs"), &Options::default()).unwrap();
        let total = |needle: &str| symbol_sizes(&asm, needle).iter().map(|x| x.1).sum::<usize>();
        let (bloated, inner, never) = (symbol_sizes(&asm, "read_bloated"), symbol_sizes(&asm, "read_inner"), symbol_sizes(&asm, "read_never"));
        println!("bloated {bloated:?}\ninner {inner:?}\nnever {never:?}");
        // One copy per type, minus those LLVM merged because their machine code is identical (`String` and `Vec<u8>`).
        assert!(bloated.len() >= 4 && bloated.iter().all(|x| x.1 > 60), "{bloated:?}");
        // Without the attribute LLVM inlines the nested function into the wrappers again: no saving.
        assert!(total("read_inner") * 10 > total("read_bloated") * 9, "inner {} vs bloated {}", total("read_inner"), total("read_bloated"));
        // With it, the wrappers are tiny and one shared body remains. (LLVM also merges the identical `inner` of
        // `read_inner` and `read_never` into one symbol, so the shared body is found by its nested name.)
        let body = symbol_sizes(&asm, "5inner").iter().map(|x| x.1).max().expect("a shared body");
        assert!(never.iter().all(|x| x.1 < 40), "{never:?}");
        assert!((total("read_never") + body) * 2 < total("read_bloated"), "never {} + body {body} vs bloated {}", total("read_never"), total("read_bloated"));
    }
}
