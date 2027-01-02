#!/usr/bin/env python3
"""Writes catalog.json, which `lab.ps1 add` reads: every step of the guide with its link and the kind of machine it needs.

    python3 make_catalog.py <site_data.json>
"""
import json
import pathlib
import sys

# Steps whose platform alone would pick the wrong machine. Everything else follows from the platform.
ON = {
    "rkr-windowskernel-220": ["win7", "xp"],
    "lena": ["xp", "win7"],
    "hevd": ["win-target", "win7"],
}
NOTES = {
    "rkr-windowskernel-220": "Its driver is 32-bit, so it only loads in 32-bit Windows. You can also solve it by reading.",
    "kx-hevd-early": "The NULL pointer bugs in this part need Windows 7: later versions no longer let a program map address 0.",
    "xla-ctf-2026-lactf-1986": "A 16-bit DOS program. Run it in DOSBox, which the linux machine has.",
}


def main():
    data = json.loads(pathlib.Path(sys.argv[1]).read_text())
    here = pathlib.Path(__file__).resolve().parent
    own = {p.name for p in (here.parent / "content/security/files").iterdir() if p.is_dir()}
    steps = {}
    for group in data["levels"] + data["tracks"]:
        for step in group["steps"]:
            sid = step["id"]
            entry = {"title": step["title"], "platform": step.get("platform", "any")}
            if step.get("urls"):
                entry["url"] = step["urls"][0][1]
            if sid in own:
                entry["own"] = True
            on = ON.get(sid) or (["xp", "win7"] if sid.startswith("reb-lessons-") else None)
            on = on or (["win7", "xp", "win10"] if sid.startswith("winexp-vulnserver") else None)
            if on:
                entry["on"] = on
            if sid in NOTES:
                entry["note"] = NOTES[sid]
            steps[sid] = entry
    lines = ",\n".join(f"        {json.dumps(k)}: {json.dumps(v, ensure_ascii=False)}" for k, v in sorted(steps.items()))
    (here / "catalog.json").write_text('{\n    "steps": {\n' + lines + "\n    }\n}\n", encoding="utf-8")
    print(f"{len(steps)} steps")


if __name__ == "__main__":
    main()
