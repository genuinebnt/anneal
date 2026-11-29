//! Spec examples 228 to 326: the container blocks (block quotes, list items, lists).

// (spec example number, markdown, expected HTML)
pub(crate) const CONTAINER_BLOCKS: &[(u16, &str, &str)] = &[
    (
        228,
        "> # Foo\n> bar\n> baz\n",
        "<blockquote>\n<h1>Foo</h1>\n<p>bar\nbaz</p>\n</blockquote>\n",
    ),
    (
        230,
        "   > # Foo\n   > bar\n > baz\n",
        "<blockquote>\n<h1>Foo</h1>\n<p>bar\nbaz</p>\n</blockquote>\n",
    ),
    (
        232,
        "> # Foo\n> bar\nbaz\n",
        "<blockquote>\n<h1>Foo</h1>\n<p>bar\nbaz</p>\n</blockquote>\n",
    ),
    (
        234,
        "> foo\n---\n",
        "<blockquote>\n<p>foo</p>\n</blockquote>\n<hr />\n",
    ),
    (
        236,
        ">     foo\n    bar\n",
        "<blockquote>\n<pre><code>foo\n</code></pre>\n</blockquote>\n<pre><code>bar\n</code></pre>\n",
    ),
    (
        238,
        "> foo\n    - bar\n",
        "<blockquote>\n<p>foo\n- bar</p>\n</blockquote>\n",
    ),
    (240, ">\n>  \n> \n", "<blockquote>\n</blockquote>\n"),
    (
        242,
        "> foo\n\n> bar\n",
        "<blockquote>\n<p>foo</p>\n</blockquote>\n<blockquote>\n<p>bar</p>\n</blockquote>\n",
    ),
    (
        244,
        "> foo\n>\n> bar\n",
        "<blockquote>\n<p>foo</p>\n<p>bar</p>\n</blockquote>\n",
    ),
    (
        246,
        "> aaa\n***\n> bbb\n",
        "<blockquote>\n<p>aaa</p>\n</blockquote>\n<hr />\n<blockquote>\n<p>bbb</p>\n</blockquote>\n",
    ),
    (
        248,
        "> bar\n\nbaz\n",
        "<blockquote>\n<p>bar</p>\n</blockquote>\n<p>baz</p>\n",
    ),
    (
        250,
        "> > > foo\nbar\n",
        "<blockquote>\n<blockquote>\n<blockquote>\n<p>foo\nbar</p>\n</blockquote>\n</blockquote>\n</blockquote>\n",
    ),
    (
        253,
        "A paragraph\nwith two lines.\n\n    indented code\n\n> A block quote.\n",
        "<p>A paragraph\nwith two lines.</p>\n<pre><code>indented code\n</code></pre>\n<blockquote>\n<p>A block quote.</p>\n</blockquote>\n",
    ),
    (
        255,
        "- one\n\n two\n",
        "<ul>\n<li>one</li>\n</ul>\n<p>two</p>\n",
    ),
    (
        258,
        " -    one\n\n      two\n",
        "<ul>\n<li>\n<p>one</p>\n<p>two</p>\n</li>\n</ul>\n",
    ),
    (261, "-one\n\n2.two\n", "<p>-one</p>\n<p>2.two</p>\n"),
    (
        263,
        "1.  foo\n\n    ```\n    bar\n    ```\n\n    baz\n\n    > bam\n",
        "<ol>\n<li>\n<p>foo</p>\n<pre><code>bar\n</code></pre>\n<p>baz</p>\n<blockquote>\n<p>bam</p>\n</blockquote>\n</li>\n</ol>\n",
    ),
    (266, "1234567890. not ok\n", "<p>1234567890. not ok</p>\n"),
    (269, "-1. not ok\n", "<p>-1. not ok</p>\n"),
    (
        271,
        "  10.  foo\n\n           bar\n",
        "<ol start=\"10\">\n<li>\n<p>foo</p>\n<pre><code>bar\n</code></pre>\n</li>\n</ol>\n",
    ),
    (
        274,
        "1.      indented code\n\n   paragraph\n\n       more code\n",
        "<ol>\n<li>\n<pre><code> indented code\n</code></pre>\n<p>paragraph</p>\n<pre><code>more code\n</code></pre>\n</li>\n</ol>\n",
    ),
    (
        277,
        "-  foo\n\n   bar\n",
        "<ul>\n<li>\n<p>foo</p>\n<p>bar</p>\n</li>\n</ul>\n",
    ),
    (279, "-   \n  foo\n", "<ul>\n<li>foo</li>\n</ul>\n"),
    (
        282,
        "- foo\n-   \n- bar\n",
        "<ul>\n<li>foo</li>\n<li></li>\n<li>bar</li>\n</ul>\n",
    ),
    (
        285,
        "foo\n*\n\nfoo\n1.\n",
        "<p>foo\n*</p>\n<p>foo\n1.</p>\n",
    ),
    (
        287,
        "  1.  A paragraph\n      with two lines.\n\n          indented code\n\n      > A block quote.\n",
        "<ol>\n<li>\n<p>A paragraph\nwith two lines.</p>\n<pre><code>indented code\n</code></pre>\n<blockquote>\n<p>A block quote.</p>\n</blockquote>\n</li>\n</ol>\n",
    ),
    (
        290,
        "  1.  A paragraph\nwith two lines.\n\n          indented code\n\n      > A block quote.\n",
        "<ol>\n<li>\n<p>A paragraph\nwith two lines.</p>\n<pre><code>indented code\n</code></pre>\n<blockquote>\n<p>A block quote.</p>\n</blockquote>\n</li>\n</ol>\n",
    ),
    (
        293,
        "> 1. > Blockquote\n> continued here.\n",
        "<blockquote>\n<ol>\n<li>\n<blockquote>\n<p>Blockquote\ncontinued here.</p>\n</blockquote>\n</li>\n</ol>\n</blockquote>\n",
    ),
    (
        295,
        "- foo\n - bar\n  - baz\n   - boo\n",
        "<ul>\n<li>foo</li>\n<li>bar</li>\n<li>baz</li>\n<li>boo</li>\n</ul>\n",
    ),
    (
        298,
        "- - foo\n",
        "<ul>\n<li>\n<ul>\n<li>foo</li>\n</ul>\n</li>\n</ul>\n",
    ),
    (
        301,
        "- foo\n- bar\n+ baz\n",
        "<ul>\n<li>foo</li>\n<li>bar</li>\n</ul>\n<ul>\n<li>baz</li>\n</ul>\n",
    ),
    (
        302,
        "1. foo\n2. bar\n3) baz\n",
        "<ol>\n<li>foo</li>\n<li>bar</li>\n</ol>\n<ol start=\"3\">\n<li>baz</li>\n</ol>\n",
    ),
    (
        304,
        "The number of windows in my house is\n14.  The number of doors is 6.\n",
        "<p>The number of windows in my house is\n14.  The number of doors is 6.</p>\n",
    ),
    (
        306,
        "- foo\n\n- bar\n\n\n- baz\n",
        "<ul>\n<li>\n<p>foo</p>\n</li>\n<li>\n<p>bar</p>\n</li>\n<li>\n<p>baz</p>\n</li>\n</ul>\n",
    ),
    (
        308,
        "- foo\n- bar\n\n<!-- -->\n\n- baz\n- bim\n",
        "<ul>\n<li>foo</li>\n<li>bar</li>\n</ul>\n<!-- -->\n<ul>\n<li>baz</li>\n<li>bim</li>\n</ul>\n",
    ),
    (
        310,
        "- a\n - b\n  - c\n   - d\n  - e\n - f\n- g\n",
        "<ul>\n<li>a</li>\n<li>b</li>\n<li>c</li>\n<li>d</li>\n<li>e</li>\n<li>f</li>\n<li>g</li>\n</ul>\n",
    ),
    (
        312,
        "- a\n - b\n  - c\n   - d\n    - e\n",
        "<ul>\n<li>a</li>\n<li>b</li>\n<li>c</li>\n<li>d\n- e</li>\n</ul>\n",
    ),
    (
        314,
        "- a\n- b\n\n- c\n",
        "<ul>\n<li>\n<p>a</p>\n</li>\n<li>\n<p>b</p>\n</li>\n<li>\n<p>c</p>\n</li>\n</ul>\n",
    ),
    (
        315,
        "* a\n*\n\n* c\n",
        "<ul>\n<li>\n<p>a</p>\n</li>\n<li></li>\n<li>\n<p>c</p>\n</li>\n</ul>\n",
    ),
    (
        317,
        "- a\n- b\n\n  [ref]: /url\n- d\n",
        "<ul>\n<li>\n<p>a</p>\n</li>\n<li>\n<p>b</p>\n</li>\n<li>\n<p>d</p>\n</li>\n</ul>\n",
    ),
    (
        319,
        "- a\n  - b\n\n    c\n- d\n",
        "<ul>\n<li>a\n<ul>\n<li>\n<p>b</p>\n<p>c</p>\n</li>\n</ul>\n</li>\n<li>d</li>\n</ul>\n",
    ),
    (
        321,
        "- a\n  > b\n  ```\n  c\n  ```\n- d\n",
        "<ul>\n<li>a\n<blockquote>\n<p>b</p>\n</blockquote>\n<pre><code>c\n</code></pre>\n</li>\n<li>d</li>\n</ul>\n",
    ),
    (
        323,
        "- a\n  - b\n",
        "<ul>\n<li>a\n<ul>\n<li>b</li>\n</ul>\n</li>\n</ul>\n",
    ),
    (
        325,
        "* foo\n  * bar\n\n  baz\n",
        "<ul>\n<li>\n<p>foo</p>\n<ul>\n<li>bar</li>\n</ul>\n<p>baz</p>\n</li>\n</ul>\n",
    ),
];
