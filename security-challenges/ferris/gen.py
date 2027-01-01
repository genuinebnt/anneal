"""One ticket per bad ending of ferris.rs, and the fingerprints check.py needs."""
import hashlib
import re
from pathlib import Path

SOURCE = (Path(__file__).resolve().parent / "ferris.rs").read_text()

# (ticket, text on the line that stops it, the exact spot on that line)
PANICS = [
    (":30:7:3", "name.chars().next().expect(", "expect("),
    ("Zoé:30:7:3", "(first, &name[..", "[.."),
    ("Ada:30:cat:3", "ticket.cabin.parse::<u8>()", "unwrap()"),
    ("Ada:30:16:3", "CABINS[cabin].unwrap()", "CABINS[cabin]"),
    ("Ada:30:13:3", "CABINS[cabin].unwrap()", "unwrap()"),
    ("Ada:60:3:3", "limit - (", "limit - ("),
    ("Ada:30:7:5", "u32::from(room) /", "u32::from(room) /"),
    ("anna:30:7:3", "*bell.borrow_mut() += 1", "borrow_mut()"),
]
ERRORS = [("Ada:30:7", "Error: Torn"), ("Ada:9:7:3", "Error: TooYoung")]


def place(line, spot):
    """file:line:column, the way a panic message prints it."""
    row, text = next((i, t) for i, t in enumerate(SOURCE.splitlines(), 1) if line in t)
    return f"ferris.rs:{row}:{text.index(spot) + 1}"


def endings():
    """{ticket: ending} in the order the program reaches them."""
    return dict(ERRORS) | {ticket: place(line, spot) for ticket, line, spot in PANICS}


def short(text):
    return hashlib.sha256(text.encode()).hexdigest()[:8]


def code():
    """check.py prints this from the endings that the player reached."""
    return "FERRIS-" + hashlib.sha256("\n".join(sorted(endings().values())).encode()).hexdigest()[:10].upper()


def constants():
    assert len(re.findall(r"@\w+@", SOURCE)) == 0
    return {"ENDINGS": "".join(f'    "{e}",\n' for e in sorted(map(short, endings().values())))}
