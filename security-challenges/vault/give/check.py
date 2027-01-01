#!/usr/bin/env python3
"""Check your key generator for Vault door.

    python3 check.py python3 keygen.py

Put your own command after check.py. It is run once for each of 100 names, with the name as its
last argument, and must print the serial and nothing else. This file holds only short fingerprints
of the serials, so reading it won't help you. The code at the end is made from your own serials.
"""
import hashlib
import subprocess
import sys

NAMES = [
@NAMES@]


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    serials = []
    for number, (name, want) in enumerate(NAMES, 1):
        try:
            run = subprocess.run([*sys.argv[1:], name], capture_output=True, text=True, timeout=20)
        except FileNotFoundError:
            sys.exit(f"I can't find the command {sys.argv[1]!r}.")
        except subprocess.TimeoutExpired:
            sys.exit(f"Your generator took more than 20 seconds for {name!r}.")
        serial = run.stdout.strip().upper()
        if run.returncode:
            sys.exit(f"Your generator stopped with an error for {name!r}:\n{run.stderr.strip()}")
        if hashlib.sha256(f"{name}:{serial}".encode()).hexdigest()[:8] != want:
            sys.exit(f"{number - 1} right, then a wrong serial for {name!r}: {serial!r}")
        serials.append(serial)
    code = hashlib.sha256("\n".join(serials).encode()).hexdigest()[:10].upper()
    print(f"All {len(NAMES)} are right. Your code is VAULT-{code}")


if __name__ == "__main__":
    main()
