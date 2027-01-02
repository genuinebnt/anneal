#!/bin/bash
# Unpacks /tmp/lab/challenge.zip into the folder $1 and makes its Linux programs runnable, since a zip from Windows loses that.
python3 - "$1" <<'PY'
import os, sys, zipfile
to = sys.argv[1]
os.makedirs(to, exist_ok=True)
with zipfile.ZipFile('/tmp/lab/challenge.zip') as z:
    for item in z.infolist():
        # Windows PowerShell writes backslashes as the separator.
        item.filename = item.filename.replace('\\', '/')
        z.extract(item, to)
for folder, _, names in os.walk(to):
    for name in names:
        path = os.path.join(folder, name)
        with open(path, 'rb') as f:
            if f.read(4)[:4] == b'\x7fELF' or name.endswith('.sh'):
                os.chmod(path, 0o755)
PY
rm -f /tmp/lab/challenge.zip
