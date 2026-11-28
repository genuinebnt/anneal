# Chapter `std_tour`: suggested reading order

Ordered simple -> intermediate -> advanced (then alphabetical). Skim `Use in:` and `COMMON USES` in each header first. Cross-chapter order is in [the tracks](../tracks/).

| # | Recipe | Level | What it is |
|---|---|---|---|
| 1 | [`std_char_ascii_unicode`](../../examples/std_tour/std_char_ascii_unicode.rs) | simple | `char` and `u8` ASCII/Unicode methods: classification, case, digits, conversions, UTF-16, and byte-level lexers. |
| 2 | [`std_option_methods`](../../examples/std_tour/std_option_methods.rs) | simple | Option<T> look-up page: every common method, with the scenario where it is the right tool. |
| 3 | [`std_result_methods`](../../examples/std_tour/std_result_methods.rs) | simple | Result<T, E> look-up page: combinators, collecting, `?` with From, Box<dyn Error>, exit codes. |
| 4 | [`std_str_search_split_parse`](../../examples/std_tour/std_str_search_split_parse.rs) | simple | `str` end to end: search, split, trim, case, parse, UTF-8 boundaries, and the scenarios they are used for. |
| 5 | [`std_vec_vecdeque_methods`](../../examples/std_tour/std_vec_vecdeque_methods.rs) | simple | Vec<T> and VecDeque<T> look-up page: editing, bulk moves, capacity, ring-buffer queues. |
| 6 | [`std_any_error_marker_traits`](../../examples/std_tour/std_any_error_marker_traits.rs) | intermediate | std::any (Any, TypeId, downcast), std::error::Error (source chains, boxing), marker and auto traits. |
| 7 | [`std_array_tuple_unit_never`](../../examples/std_tour/std_array_tuple_unit_never.rs) | intermediate | arrays [T; N], tuples, the unit type (), and "never" (`!`, Infallible, empty enums), plus zero-sized types. |
| 8 | [`std_btree_binaryheap_ordered`](../../examples/std_tour/std_btree_binaryheap_ordered.rs) | intermediate | ordered collections: `BTreeMap`, `BTreeSet` and `BinaryHeap` by use case. |
| 9 | [`std_bufreader_bufwriter_patterns`](../../examples/std_tour/std_bufreader_bufwriter_patterns.rs) | intermediate | `BufReader`, `BufWriter`, `LineWriter` in depth, with syscall counting. |
| 10 | [`std_cmp_hash_default_traits`](../../examples/std_tour/std_cmp_hash_default_traits.rs) | intermediate | PartialEq/Eq/PartialOrd/Ord, Ordering, Reverse, sorting by key, Hash/Hasher/BuildHasher, Default. |
| 11 | [`std_collections_choice_guide`](../../examples/std_tour/std_collections_choice_guide.rs) | intermediate | which collection? Ten workloads, each solved with the right structure, with COUNTED comparisons |
| 12 | [`std_convert_from_into_asref`](../../examples/std_tour/std_convert_from_into_asref.rs) | intermediate | conversion traits: From/Into/TryFrom/AsRef/Borrow/FromStr/Display/Default/FromIterator/IntoIterator/Extend/Deref. |
| 13 | [`std_cow_borrow_toowned`](../../examples/std_tour/std_cow_borrow_toowned.rs) | intermediate | Cow<'a, B>, Borrow, ToOwned: allocate only when you must; Borrow vs AsRef vs Deref. |
| 14 | [`std_env_args_vars`](../../examples/std_tour/std_env_args_vars.rs) | intermediate | std::env (args, environment variables, process paths), a hand-written CLI parser, layered config, |
| 15 | [`std_float_methods_total_order`](../../examples/std_tour/std_float_methods_total_order.rs) | intermediate | f32/f64 look-up page: rounding, special values, comparison and total order, approximate equality, |
| 16 | [`std_fmt_display_debug_deep`](../../examples/std_tour/std_fmt_display_debug_deep.rs) | intermediate | the format string mini-language, Display and Debug by hand, Formatter methods, fmt::Write vs io::Write. |
| 17 | [`std_fs_file_operations_usecases`](../../examples/std_tour/std_fs_file_operations_usecases.rs) | intermediate | `std::fs` by use case: OpenOptions matrix, metadata, directories, atomic writes, walks, append log, rotation. |
| 18 | [`std_fs_watch_polling_tempdir_testing`](../../examples/std_tour/std_fs_watch_polling_tempdir_testing.rs) | intermediate | testing code that touches the filesystem, a polling directory watcher, and single-instance guards, using only std. |
| 19 | [`std_hashmap_entry_api_patterns`](../../examples/std_tour/std_hashmap_entry_api_patterns.rs) | intermediate | HashMap and HashSet in depth, with the Entry API as the centrepiece. |
| 20 | [`std_integer_methods_overflow`](../../examples/std_tour/std_integer_methods_overflow.rs) | intermediate | integer methods look-up page: overflow families, division, bits, bytes, `as` casts, NonZero. |
| 21 | [`std_io_read_write_seek_traits`](../../examples/std_tour/std_io_read_write_seek_traits.rs) | intermediate | `Read`, `Write`, `BufRead`, `Seek`, `Cursor` and `io::Error` by realistic example. |
| 22 | [`std_io_stdio_terminal_text_processing`](../../examples/std_tour/std_io_stdio_terminal_text_processing.rs) | intermediate | stdin, stdout, stderr and terminal behaviour: writing command-line filters that are correct in a pipe and testable without one. |
| 23 | [`std_iterator_adapters_lazy`](../../examples/std_tour/std_iterator_adapters_lazy.rs) | intermediate | every lazy Iterator adapter, with laziness proven by side-effect logs. |
| 24 | [`std_iterator_consumers`](../../examples/std_tour/std_iterator_consumers.rs) | intermediate | every consuming Iterator method, with a use case each. |
| 25 | [`std_mem_replace_take_swap_forget`](../../examples/std_tour/std_mem_replace_take_swap_forget.rs) | intermediate | `std::mem` by use case: take, replace, swap, drop, forget, sizes, discriminants, `ManuallyDrop`, `MaybeUninit`. |
| 26 | [`std_net_tcp_udp_ip_addr`](../../examples/std_tour/std_net_tcp_udp_ip_addr.rs) | intermediate | `std::net` by use case: IP and socket addresses, CIDR checks, blocking TCP and UDP on loopback, framing, timeouts, shutdown. |
| 27 | [`std_num_parsing_formatting`](../../examples/std_tour/std_num_parsing_formatting.rs) | intermediate | number parsing and formatting end to end: FromStr with every error, radix, grouping, hex dumps, |
| 28 | [`std_ops_traits_overloading`](../../examples/std_tour/std_ops_traits_overloading.rs) | intermediate | std::ops look-up page: arithmetic and bit operators, Index, Deref, Drop, closure traits, ranges, |
| 29 | [`std_panic_process_exit_catch`](../../examples/std_tour/std_panic_process_exit_catch.rs) | intermediate | panics (payloads, catch_unwind, hooks, drop order), ending a process (exit, abort, ExitCode) and |
| 30 | [`std_path_pathbuf_ffi_strings`](../../examples/std_tour/std_path_pathbuf_ffi_strings.rs) | intermediate | `Path`, `PathBuf`, `OsStr`, `OsString`, `CString`, `CStr`: paths, safe joins, platform strings, FFI strings. |
| 31 | [`std_process_command_pipelines`](../../examples/std_tour/std_process_command_pipelines.rs) | intermediate | `std::process` by use case: Command, pipes, pipelines, exit statuses, timeouts, signals. |
| 32 | [`std_slice_chunks_windows_split`](../../examples/std_tour/std_slice_chunks_windows_split.rs) | intermediate | slicing a slice: chunks, chunks_exact, rchunks, windows, as_chunks, chunk_by, split*, split_at_mut. |
| 33 | [`std_slice_search_sort_binary`](../../examples/std_tour/std_slice_search_sort_binary.rs) | intermediate | slice look-up page: access, search, binary search, sorting, selection, rearranging, copying. |
| 34 | [`std_smart_pointers_use_cases`](../../examples/std_tour/std_smart_pointers_use_cases.rs) | intermediate | Box, Rc/Weak, Arc, Cell/RefCell/OnceCell/LazyCell/OnceLock/LazyLock: one real use case each. |
| 35 | [`std_string_building_utf8`](../../examples/std_tour/std_string_building_utf8.rs) | intermediate | `String` building and mutation, `fmt::Write`, allocation counting, UTF-8 encoding by hand, and string-type memory sizes. |
| 36 | [`std_sync_primitives_use_cases`](../../examples/std_tour/std_sync_primitives_use_cases.rs) | intermediate | `std::sync` and thread coordination by use case: Mutex, RwLock, Condvar, Once, OnceLock, LazyLock, Barrier, mpsc, Arc. |
| 37 | [`std_thread_scope_local_park`](../../examples/std_tour/std_thread_scope_local_park.rs) | intermediate | `std::thread` in practice: ownership across threads, scoped parallelism, panic handling, worker pools, thread locals, parking. |
| 38 | [`std_time_instant_duration_systemtime`](../../examples/std_tour/std_time_instant_duration_systemtime.rs) | intermediate | `std::time` by use case: Duration, Instant, SystemTime, deadlines, backoff, testable clocks. |
| 39 | [`std_vecdeque_linkedlist_ring_buffers`](../../examples/std_tour/std_vecdeque_linkedlist_ring_buffers.rs) | intermediate | `VecDeque` as the standard ring buffer, when `LinkedList` is justified, and how to choose a priority structure by counting work. |
| 40 | [`std_alloc_layout_global_allocator`](../../examples/std_tour/std_alloc_layout_global_allocator.rs) | advanced | the core / alloc / std layers, Layout arithmetic, the raw allocation API and a counting |
| 41 | [`std_atomics_ordering_use_cases`](../../examples/std_tour/std_atomics_ordering_use_cases.rs) | advanced | atomic types by method and by use case, with the ordering each use needs and why. |
| 42 | [`std_hash_collections_io_serialization_formats`](../../examples/std_tour/std_hash_collections_io_serialization_formats.rs) | advanced | hand-rolled serialisation on `std::io`: endian integers, varints, length-prefixed records, checksums, versioned headers, hostile input. |
| 43 | [`std_iterator_sources_custom`](../../examples/std_tour/std_iterator_sources_custom.rs) | advanced | iterator sources, writing your own iterators, and iterator-returning APIs. |
| 44 | [`std_ptr_nonnull_slices_raw`](../../examples/std_tour/std_ptr_nonnull_slices_raw.rs) | advanced | raw pointers, `NonNull`, slices from raw parts, pointer arithmetic, alignment and provenance, each unsafe step justified. |
| 45 | [`std_signals_env_exit_hooks_ctrlc`](../../examples/std_tour/std_signals_env_exit_hooks_ctrlc.rs) | advanced | Unix signals with `libc`, Ctrl-C and SIGTERM shutdown, SIGPIPE, environment variables, exit hooks, and which destructors run. |
