#!/usr/bin/env python3
"""Turn a keymap dump from a real Neovim (tools/vim/dump_keys.lua) into a key profile for the Vim tutor.

Usage:
    DUMP_OUT=/tmp/maps.json nvim --headless -c "luafile tools/vim/dump_keys.lua"
    python3 tools/vim/key_profile.py /tmp/maps.json content/vim/profiles/mine.json

The profile lists every mapping that has a description, written the way the tutor shows keys
(`Space f f`, `Ctrl-a`, `Alt-Shift-Up`), grouped by mode, plus the which-key group names.
"""
import json
import re
import sys

NAMES = {" ": "Space", "<Tab>": "Tab", "<S-Tab>": "Shift-Tab", "<CR>": "Enter", "<Esc>": "Esc", "<BS>": "Backspace",
         "<lt>": "<", "<Bslash>": "\\", "<Up>": "Up", "<Down>": "Down", "<Left>": "Left", "<Right>": "Right"}


def pretty(lhs: str) -> str:
    out = []
    for tok in re.findall(r"<[^>]+>|.", lhs):
        if tok in NAMES:
            out.append(NAMES[tok])
            continue
        m = re.fullmatch(r"<([CMSA])-(.+)>", tok)
        if m:
            mods = {"C": "Ctrl", "M": "Alt", "A": "Alt", "S": "Shift"}
            inner = m.group(2)
            parts = re.match(r"(?:([CMSA])-)?(.+)", inner)
            mod2 = mods[parts.group(1)] + "-" if parts.group(1) else ""
            key = NAMES.get("<" + parts.group(2) + ">", parts.group(2))
            if len(key) == 1:
                key = key.lower() if mods[m.group(1)] == "Ctrl" else key
            out.append(f"{mods[m.group(1)]}-{mod2}{key}")
            continue
        out.append(tok)
    return " ".join(out)


def main(src: str, dst: str) -> None:
    d = json.load(open(src))
    modes: dict[str, list[dict]] = {}
    seen = set()
    for m in sorted(d["maps"], key=lambda m: (m["mode"], m["lhs"])):
        if not m["desc"] or m["lhs"].startswith("<Plug>") or "which_key_ignore" in m["desc"]:
            continue
        if m["desc"].startswith(":help ") or m["desc"].startswith("vim.snippet") or "MiniPairs" in m["desc"]:
            continue
        if "action for" in m["desc"]:
            continue
        key = (m["mode"], m["lhs"])
        if key in seen:
            continue
        seen.add(key)
        modes.setdefault(m["mode"], []).append({"keys": pretty(m["lhs"]), "desc": m["desc"]})
    profile = {
        "name": "mine",
        "leader": "Space" if d.get("leader") == " " else d.get("leader"),
        "localleader": d.get("localleader"),
        "modes": modes,
    }
    with open(dst, "w") as f:
        json.dump(profile, f, indent=1, ensure_ascii=False)
        f.write("\n")
    print(f"{dst}: " + ", ".join(f"{k} {len(v)}" for k, v in modes.items()))


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2])
