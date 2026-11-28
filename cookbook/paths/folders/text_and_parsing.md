# Chapter `text_and_parsing`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`ndjson_serde`](../../examples/text_and_parsing/ndjson_serde.rs) | simple | serde beyond structs: tagged enums, renames, streaming NDJSON, tolerant line-by-line parsing. |
| 2 | [`csv_state_machine`](../../examples/text_and_parsing/csv_state_machine.rs) | intermediate | a CSV parser as an explicit character state machine, plus a round-trip property test. |
| 3 | [`markdown_block_parser`](../../examples/text_and_parsing/markdown_block_parser.rs) | intermediate | a CommonMark-subset parser that produces the BLOCK model of a block editor: two-phase parsing, delimiter-run emphasis, printer, HTML and flat blocks. |
| 4 | [`parser_combinators`](../../examples/text_and_parsing/parser_combinators.rs) | intermediate | hand-written parser combinators: small functions that compose into a parser. |
| 5 | [`reading_html_safely`](../../examples/text_and_parsing/reading_html_safely.rs) | intermediate | Reading HTML safely: pull links and text out of a page you don't trust. |
| 6 | [`zero_copy_lexer`](../../examples/text_and_parsing/zero_copy_lexer.rs) | intermediate | a zero-copy lexer: tokens borrow from the input via a lifetime. |
| 7 | [`binary_format_parsing`](../../examples/text_and_parsing/binary_format_parsing.rs) | advanced | safe binary format parsing: a bounds-checked Reader, TLV, a PNG-like chunk container, bit reading, zero-copy. |
| 8 | [`bytecode_vm`](../../examples/text_and_parsing/bytecode_vm.rs) | advanced | a mini compiler pipeline: lex -> Pratt parse -> AST -> optimise -> bytecode -> stack VM. |
| 9 | [`edge_dsl_parser`](../../examples/text_and_parsing/edge_dsl_parser.rs) | advanced | a tiny language: a lexer, a recursive-descent parser and errors with spans. |
| 10 | [`expression_parsing_three_ways`](../../examples/text_and_parsing/expression_parsing_three_ways.rs) | advanced | one expression language, four parsers (recursive descent, precedence climbing, Pratt, shunting-yard) that must agree. |
| 11 | [`javascript_syntax_tree`](../../examples/text_and_parsing/javascript_syntax_tree.rs) | advanced | Reading JavaScript as a syntax tree: find the addresses a script fetches, without running it. |
| 12 | [`json_parser`](../../examples/text_and_parsing/json_parser.rs) | advanced | a complete recursive-descent JSON parser with error positions, escapes, and a depth limit. |
| 13 | [`pratt_parser`](../../examples/text_and_parsing/pratt_parser.rs) | advanced | Pratt parser: precedence and associativity with "binding power". |
| 14 | [`source_maps`](../../examples/text_and_parsing/source_maps.rs) | advanced | Source maps: from a place in generated code back to the file a person wrote. |
| 15 | [`syntax_tree_diff`](../../examples/text_and_parsing/syntax_tree_diff.rs) | advanced | Comparing syntax trees: show what changed in code, not which lines moved. |
