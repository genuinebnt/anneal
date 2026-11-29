//! Spec examples 1 to 227: tabs, backslash escapes, entities, and the leaf blocks (thematic breaks, headings, code
//! blocks, HTML blocks, link reference definitions, paragraphs, blank lines).

// (spec example number, markdown, expected HTML)
pub(crate) const LEAF_BLOCKS: &[(u16, &str, &str)] = &[
    (
        1,
        "\tfoo\tbaz\t\tbim\n",
        "<pre><code>foo\tbaz\t\tbim\n</code></pre>\n",
    ),
    (
        2,
        "  \tfoo\tbaz\t\tbim\n",
        "<pre><code>foo\tbaz\t\tbim\n</code></pre>\n",
    ),
    (
        4,
        "  - foo\n\n\tbar\n",
        "<ul>\n<li>\n<p>foo</p>\n<p>bar</p>\n</li>\n</ul>\n",
    ),
    (
        5,
        "- foo\n\n\t\tbar\n",
        "<ul>\n<li>\n<p>foo</p>\n<pre><code>  bar\n</code></pre>\n</li>\n</ul>\n",
    ),
    (
        7,
        "-\t\tfoo\n",
        "<ul>\n<li>\n<pre><code>  foo\n</code></pre>\n</li>\n</ul>\n",
    ),
    (
        8,
        "    foo\n\tbar\n",
        "<pre><code>foo\nbar\n</code></pre>\n",
    ),
    (10, "#\tFoo\n", "<h1>Foo</h1>\n"),
    (
        12,
        "\\!\\\"\\#\\$\\%\\&\\'\\(\\)\\*\\+\\,\\-\\.\\/\\:\\;\\<\\=\\>\\?\\@\\[\\\\\\]\\^\\_\\`\\{\\|\\}\\~\n",
        "<p>!&quot;#$%&amp;'()*+,-./:;&lt;=&gt;?@[\\]^_`{|}~</p>\n",
    ),
    (
        14,
        "\\*not emphasized*\n\\<br/> not a tag\n\\[not a link](/foo)\n\\`not code`\n1\\. not a list\n\\* not a list\n\\# not a heading\n\\[foo]: /url \"not a reference\"\n\\&ouml; not a character entity\n",
        "<p>*not emphasized*\n&lt;br/&gt; not a tag\n[not a link](/foo)\n`not code`\n1. not a list\n* not a list\n# not a heading\n[foo]: /url &quot;not a reference&quot;\n&amp;ouml; not a character entity</p>\n",
    ),
    (16, "foo\\\nbar\n", "<p>foo<br />\nbar</p>\n"),
    (18, "    \\[\\]\n", "<pre><code>\\[\\]\n</code></pre>\n"),
    (
        20,
        "<https://example.com?find=\\*>\n",
        "<p><a href=\"https://example.com?find=%5C*\">https://example.com?find=\\*</a></p>\n",
    ),
    (
        23,
        "[foo]\n\n[foo]: /bar\\* \"ti\\*tle\"\n",
        "<p><a href=\"/bar*\" title=\"ti*tle\">foo</a></p>\n",
    ),
    (
        25,
        "&nbsp; &amp; &copy; &AElig; &Dcaron;\n&frac34; &HilbertSpace; &DifferentialD;\n&ClockwiseContourIntegral; &ngE;\n",
        "<p>\u{a0} &amp; © Æ Ď\n¾ ℋ ⅆ\n∲ ≧̸</p>\n",
    ),
    (27, "&#X22; &#XD06; &#xcab;\n", "<p>&quot; ആ ಫ</p>\n"),
    (30, "&MadeUpEntity;\n", "<p>&amp;MadeUpEntity;</p>\n"),
    (
        34,
        "``` f&ouml;&ouml;\nfoo\n```\n",
        "<pre><code class=\"language-föö\">foo\n</code></pre>\n",
    ),
    (
        36,
        "    f&ouml;f&ouml;\n",
        "<pre><code>f&amp;ouml;f&amp;ouml;\n</code></pre>\n",
    ),
    (39, "foo&#10;&#10;bar\n", "<p>foo\n\nbar</p>\n"),
    (
        42,
        "- `one\n- two`\n",
        "<ul>\n<li>`one</li>\n<li>two`</li>\n</ul>\n",
    ),
    (43, "***\n---\n___\n", "<hr />\n<hr />\n<hr />\n"),
    (45, "===\n", "<p>===</p>\n"),
    (48, "    ***\n", "<pre><code>***\n</code></pre>\n"),
    (51, " - - -\n", "<hr />\n"),
    (53, "-     -      -      -\n", "<hr />\n"),
    (56, " *-*\n", "<p><em>-</em></p>\n"),
    (59, "Foo\n---\nbar\n", "<h2>Foo</h2>\n<p>bar</p>\n"),
    (
        62,
        "# foo\n## foo\n### foo\n#### foo\n##### foo\n###### foo\n",
        "<h1>foo</h1>\n<h2>foo</h2>\n<h3>foo</h3>\n<h4>foo</h4>\n<h5>foo</h5>\n<h6>foo</h6>\n",
    ),
    (
        64,
        "#5 bolt\n\n#hashtag\n",
        "<p>#5 bolt</p>\n<p>#hashtag</p>\n",
    ),
    (
        66,
        "# foo *bar* \\*baz\\*\n",
        "<h1>foo <em>bar</em> *baz*</h1>\n",
    ),
    (
        68,
        " ### foo\n  ## foo\n   # foo\n",
        "<h3>foo</h3>\n<h2>foo</h2>\n<h1>foo</h1>\n",
    ),
    (
        71,
        "## foo ##\n  ###   bar    ###\n",
        "<h2>foo</h2>\n<h3>bar</h3>\n",
    ),
    (73, "### foo ###     \n", "<h3>foo</h3>\n"),
    (75, "# foo#\n", "<h1>foo#</h1>\n"),
    (77, "****\n## foo\n****\n", "<hr />\n<h2>foo</h2>\n<hr />\n"),
    (
        80,
        "Foo *bar*\n=========\n\nFoo *bar*\n---------\n",
        "<h1>Foo <em>bar</em></h1>\n<h2>Foo <em>bar</em></h2>\n",
    ),
    (
        82,
        "  Foo *bar\nbaz*\t\n====\n",
        "<h1>Foo <em>bar\nbaz</em></h1>\n",
    ),
    (
        85,
        "    Foo\n    ---\n\n    Foo\n---\n",
        "<pre><code>Foo\n---\n\nFoo\n</code></pre>\n<hr />\n",
    ),
    (
        88,
        "Foo\n= =\n\nFoo\n--- -\n",
        "<p>Foo\n= =</p>\n<p>Foo</p>\n<hr />\n",
    ),
    (90, "Foo\\\n----\n", "<h2>Foo\\</h2>\n"),
    (
        93,
        "> foo\nbar\n===\n",
        "<blockquote>\n<p>foo\nbar\n===</p>\n</blockquote>\n",
    ),
    (
        96,
        "---\nFoo\n---\nBar\n---\nBaz\n",
        "<hr />\n<h2>Foo</h2>\n<h2>Bar</h2>\n<p>Baz</p>\n",
    ),
    (98, "---\n---\n", "<hr />\n<hr />\n"),
    (
        101,
        "> foo\n-----\n",
        "<blockquote>\n<p>foo</p>\n</blockquote>\n<hr />\n",
    ),
    (
        104,
        "Foo\nbar\n\n---\n\nbaz\n",
        "<p>Foo\nbar</p>\n<hr />\n<p>baz</p>\n",
    ),
    (
        107,
        "    a simple\n      indented code block\n",
        "<pre><code>a simple\n  indented code block\n</code></pre>\n",
    ),
    (
        109,
        "1.  foo\n\n    - bar\n",
        "<ol>\n<li>\n<p>foo</p>\n<ul>\n<li>bar</li>\n</ul>\n</li>\n</ol>\n",
    ),
    (
        111,
        "    chunk1\n\n    chunk2\n  \n \n \n    chunk3\n",
        "<pre><code>chunk1\n\nchunk2\n\n\n\nchunk3\n</code></pre>\n",
    ),
    (
        114,
        "    foo\nbar\n",
        "<pre><code>foo\n</code></pre>\n<p>bar</p>\n",
    ),
    (
        116,
        "        foo\n    bar\n",
        "<pre><code>    foo\nbar\n</code></pre>\n",
    ),
    (
        119,
        "```\n<\n >\n```\n",
        "<pre><code>&lt;\n &gt;\n</code></pre>\n",
    ),
    (121, "``\nfoo\n``\n", "<p><code>foo</code></p>\n"),
    (
        124,
        "````\naaa\n```\n``````\n",
        "<pre><code>aaa\n```\n</code></pre>\n",
    ),
    (
        127,
        "`````\n\n```\naaa\n",
        "<pre><code>\n```\naaa\n</code></pre>\n",
    ),
    (130, "```\n```\n", "<pre><code></code></pre>\n"),
    (
        133,
        "   ```\n   aaa\n    aaa\n  aaa\n   ```\n",
        "<pre><code>aaa\n aaa\naaa\n</code></pre>\n",
    ),
    (
        136,
        "   ```\naaa\n  ```\n",
        "<pre><code>aaa\n</code></pre>\n",
    ),
    (
        139,
        "~~~~~~\naaa\n~~~ ~~\n",
        "<pre><code>aaa\n~~~ ~~\n</code></pre>\n",
    ),
    (
        142,
        "```ruby\ndef foo(x)\n  return 3\nend\n```\n",
        "<pre><code class=\"language-ruby\">def foo(x)\n  return 3\nend\n</code></pre>\n",
    ),
    (145, "``` aa ```\nfoo\n", "<p><code>aa</code>\nfoo</p>\n"),
    (
        149,
        "<table>\n  <tr>\n    <td>\n           hi\n    </td>\n  </tr>\n</table>\n\nokay.\n",
        "<table>\n  <tr>\n    <td>\n           hi\n    </td>\n  </tr>\n</table>\n<p>okay.</p>\n",
    ),
    (
        154,
        "<div id=\"foo\" class=\"bar\n  baz\">\n</div>\n",
        "<div id=\"foo\" class=\"bar\n  baz\">\n</div>\n",
    ),
    (
        159,
        "<div><a href=\"bar\">*foo*</a></div>\n",
        "<div><a href=\"bar\">*foo*</a></div>\n",
    ),
    (
        172,
        "<style\n  type=\"text/css\">\nh1 {color:red;}\n\np {color:blue;}\n</style>\nokay\n",
        "<style\n  type=\"text/css\">\nh1 {color:red;}\n\np {color:blue;}\n</style>\n<p>okay</p>\n",
    ),
    (
        177,
        "<!-- foo -->*bar*\n*baz*\n",
        "<!-- foo -->*bar*\n<p><em>baz</em></p>\n",
    ),
    (
        185,
        "Foo\n<div>\nbar\n</div>\n",
        "<p>Foo</p>\n<div>\nbar\n</div>\n",
    ),
    (
        192,
        "[foo]: /url \"title\"\n\n[foo]\n",
        "<p><a href=\"/url\" title=\"title\">foo</a></p>\n",
    ),
    (
        194,
        "[Foo*bar\\]]:my_(url) 'title (with parens)'\n\n[Foo*bar\\]]\n",
        "<p><a href=\"my_(url)\" title=\"title (with parens)\">Foo*bar]</a></p>\n",
    ),
    (
        197,
        "[foo]: /url 'title\n\nwith blank line'\n\n[foo]\n",
        "<p>[foo]: /url 'title</p>\n<p>with blank line'</p>\n<p>[foo]</p>\n",
    ),
    (200, "[foo]: <>\n\n[foo]\n", "<p><a href=\"\">foo</a></p>\n"),
    (
        204,
        "[foo]\n\n[foo]: first\n[foo]: second\n",
        "<p><a href=\"first\">foo</a></p>\n",
    ),
    (207, "[foo]: /url\n", ""),
    (
        210,
        "[foo]: /url\n\"title\" ok\n",
        "<p>&quot;title&quot; ok</p>\n",
    ),
    (
        213,
        "Foo\n[bar]: /baz\n\n[bar]\n",
        "<p>Foo\n[bar]: /baz</p>\n<p>[bar]</p>\n",
    ),
    (
        216,
        "[foo]: /url\n===\n[foo]\n",
        "<p>===\n<a href=\"/url\">foo</a></p>\n",
    ),
    (219, "aaa\n\nbbb\n", "<p>aaa</p>\n<p>bbb</p>\n"),
    (221, "aaa\n\n\nbbb\n", "<p>aaa</p>\n<p>bbb</p>\n"),
    (
        223,
        "aaa\n             bbb\n                                       ccc\n",
        "<p>aaa\nbbb\nccc</p>\n",
    ),
    (
        225,
        "    aaa\nbbb\n",
        "<pre><code>aaa\n</code></pre>\n<p>bbb</p>\n",
    ),
    (
        227,
        "  \n\naaa\n  \n\n# aaa\n\n  \n",
        "<p>aaa</p>\n<h1>aaa</h1>\n",
    ),
];
