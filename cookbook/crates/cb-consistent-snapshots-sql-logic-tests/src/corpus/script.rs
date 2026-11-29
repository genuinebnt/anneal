//! The hand-written sqllogictest script: NULLs, three-valued logic, outer joins, labels and sort modes.

pub(crate) const SCRIPT: &str = "\
# NULLs, three-valued logic, outer joins
statement ok
CREATE TABLE t(a, b)

statement ok
CREATE TABLE u(a, c)

statement ok
INSERT INTO t VALUES (1, 10), (2, NULL), (3, 30), (NULL, 40)

statement ok
INSERT INTO u VALUES (1, 100), (3, NULL), (3, 7), (NULL, 8)

statement error already exists
CREATE TABLE t(x)

statement error expected 2 values
INSERT INTO t VALUES (9, 9), (9)

statement error no such table
SELECT * FROM missing

statement error no such column
SELECT t.zz FROM t

statement error syntax error
SELECT FROM t

# the failed multi-row insert above must have left nothing behind
query II rowsort
SELECT * FROM t
----
1
10
2
NULL
3
30
NULL
40

# NULL = NULL is unknown, so neither side of this partition keeps the NULL row
query I rowsort
SELECT t.a FROM t WHERE t.a = t.a
----
1
2
3

query I nosort
SELECT t.b FROM t WHERE NOT t.b > 20
----
10

query II rowsort equi
SELECT t.a, u.c FROM t JOIN u ON t.a = u.a
----
1
100
3
7
3
NULL

# same label: the commuted ON condition must give the same answer
query II rowsort equi
SELECT t.a, u.c FROM t JOIN u ON u.a = t.a
----
1
100
3
7
3
NULL

query II rowsort
SELECT t.a, u.c FROM t LEFT JOIN u ON t.a = u.a WHERE u.c IS NULL
----
2
NULL
3
NULL
NULL
NULL

query III valuesort
SELECT t.a, t.a + 1, t.a < 2 FROM t WHERE t.a <= 2
----
0
1
1
2
2
3

onlyif reference
statement ok
INSERT INTO u VALUES (50, 50)

skipif reference
statement ok
INSERT INTO u VALUES (50, 50)
";
