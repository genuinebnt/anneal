"""Read a Parquet file written by the Rust writer with pyarrow and check it against the sample rule.
Usage: python3 verify.py file.parquet N   (exit 0 and print 'ok' on success)"""
import sys, pyarrow.parquet as pq
sys.path.insert(0, __file__.rsplit("/", 1)[0])
from make_fixtures import sample

path, n = sys.argv[1], int(sys.argv[2])
got = pq.read_table(path)
want = sample(n)
assert got.num_rows == want.num_rows, (got.num_rows, want.num_rows)
for name in want.column_names:
    assert got.column(name).to_pylist() == want.column(name).to_pylist(), name
md = pq.ParquetFile(path).metadata
rg0 = md.row_group(0)
stats = {rg0.column(i).path_in_schema: rg0.column(i).statistics for i in range(rg0.num_columns)}
assert stats["id"].min == 0 and stats["id"].has_min_max, stats["id"]
assert stats["name"].null_count == sum(1 for i in range(min(n, md.row_group(0).num_rows)) if i % 7 == 3)
print("ok")
