"""Write the pyarrow side of the interop fixtures. Run:  python3 make_fixtures.py ../fixtures
The table is the same rule as `sample_table` in src/types.rs (a test compares them value by value)."""
import sys, pyarrow as pa, pyarrow.parquet as pq

NAMES = ["alpha", "beta", "gamma", "delta", "epsilon"]
CITIES = ["Oslo", "Lima", "Pune", "Kyiv"]

def sample(n):
    schema = pa.schema([
        pa.field("id", pa.int64(), nullable=False),
        pa.field("name", pa.string(), nullable=True),
        pa.field("score", pa.float64(), nullable=True),
        pa.field("flag", pa.bool_(), nullable=False),
        pa.field("qty", pa.int32(), nullable=True),
        pa.field("city", pa.string(), nullable=False),
    ])
    cols = [
        [i for i in range(n)],
        [NAMES[i % 5] if i % 7 != 3 else None for i in range(n)],
        [i * 0.25 if i % 11 != 5 else None for i in range(n)],
        [i % 3 == 0 for i in range(n)],
        [i % 50 if i % 13 != 7 else None for i in range(n)],
        [CITIES[i % 4] for i in range(n)],
    ]
    return pa.table(cols, schema=schema)

if __name__ == "__main__":
    out = sys.argv[1]
    t = sample(300)
    common = dict(compression="none", data_page_version="1.0", write_statistics=True, row_group_size=100, data_page_size=1024)
    pq.write_table(t, f"{out}/pyarrow_dict.parquet", use_dictionary=True, **common)
    pq.write_table(t, f"{out}/pyarrow_plain.parquet", use_dictionary=False, **common)
    print("written", pa.__version__)
