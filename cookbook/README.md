# Cookbook

Small runnable Rust recipes for concepts you will meet while building a workflow engine. Each recipe states the
pattern, where you will use it, and a real repo that does it for real. They deliberately use *other domains*
(recipes, transit maps, print queues) so they teach the technique without giving away the solution to your own project.

Run: `cd cookbook && cargo run --release --example index_graph`

| Recipe | Concept | Used in |
|---|---|---|
| serde_defaults | typed JSON, defaults, strict rejection | loading definitions, schemas |
| error_enum | error enum, `?`, thin `main` | bad input, validation errors |
| newtype_ids | newtype ids, typed indices | typed ids, graph indices |
| index_graph | interning, `Vec<Vec<id>>`, iterative BFS | dependency graphs at scale |
| heap_tiebreak | `BinaryHeap` + `Reverse`, deterministic ties | deterministic ordering |
| bufwriter | buffered output (about 200x faster here) | large CLI output |
| joinset_semaphore | bounded concurrency with a proven limit | concurrent executor |
| arena_ids | arena of nodes with typed ids | large graphs, a DSL |

Add a recipe whenever your project needs a pattern you could not invent alone.
