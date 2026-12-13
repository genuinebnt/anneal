#!/usr/bin/env python3
"""The shared fixture for the effort table: every par in content/vim and some edge cases, with what effort.py makes of them.

The web app's port (web/src/vim/effort.ts) is tested against it (web/src/vim.test.ts), and that test runs this script
with --check, so the two cannot drift apart.

    python3 tools/vim/effort_fixture.py          # rewrite tools/vim/effort_fixture.json
    python3 tools/vim/effort_fixture.py --check  # print what it would write, change nothing
"""
import json
import pathlib
import re
import sys
import tomllib

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from effort import effort10, run_cost10  # noqa: E402
from verify import par_keys  # noqa: E402

EXTRA = ["jjj", "3j", "4j", "jjjj", "5b", "2G 5w", "jj", "2j", "<C-d>", "<C-r>", "f(", "dt)", ":%s/a/b/g<CR>", "<lt>", "<Space>",
         "{}", "\"ayy", "~", "`a", "'a", ";", ",", ".", "/", "?", "<>", "!@#$%^&*()", "[]'-=\\", "_+|", "é", "<BS><Tab>"]
EXTRA_PARS = ['\\"ayy j \\"ap', 'cw "sum" <Esc>', 'i "a \\"b\\" <c>" <Esc>', ': "s/<a>/b/" <CR>', '$ b b', 'jj', '3j', 'dd . .']


def tokens(par: str) -> list[str]:
    out = []
    for tok in re.findall(r'"(?:[^"\\]|\\.)*"|\S+', par):
        if tok.startswith('"') and len(tok) >= 2 and tok.endswith('"'):
            out.append(tok[1:-1].replace('\\"', '"').replace("\\\\", "\\").replace("<", "<lt>"))
        else:
            out.append(tok.replace('\\"', '"'))
    return out


def build() -> dict:
    pars = []
    for path in sorted((HERE.parents[1] / "content" / "vim" / "tracks").rglob("*.toml")):
        for rep in tomllib.loads(path.read_text()).get("rep", []):
            pars.append(rep["par"])
    pars = sorted(set(pars + EXTRA_PARS))
    return {
        "notation": [{"keys": k, "effort10": effort10(k)} for k in EXTRA],
        "par": [{"par": p, "notation": par_keys(p)[0], "count": par_keys(p)[1], "tokens": tokens(p), "run_cost10": run_cost10(tokens(p))} for p in pars],
    }


if __name__ == "__main__":
    text = json.dumps(build(), indent=1, ensure_ascii=False) + "\n"
    if "--check" in sys.argv:
        sys.stdout.write(text)
    else:
        (HERE / "effort_fixture.json").write_text(text)
