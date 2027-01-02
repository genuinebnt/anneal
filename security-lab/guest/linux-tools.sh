#!/bin/bash
# Installs the tools named in /tmp/lab/request.txt, one per line:  apt <packages>   or   do <name of a function below>
# Carries on after a failure, and writes one line per tool to /tmp/lab/tools.status.
export DEBIAN_FRONTEND=noninteractive
work=$(mktemp -d); status=/tmp/lab/tools.status; : > "$status"

fetch() { # url sha256 file
    curl -fsSL --retry 5 -o "$work/$3" "$1" && echo "$2  $work/$3" | sha256sum -c --quiet
}
pwndbg() {
    fetch https://github.com/pwndbg/pwndbg/releases/download/2026.10.28/pwndbg_2026.10.28_amd64.deb \
        9606564b819777af7517c1e9f9ddd0f02257e5ebc99b13c39a1ebe740c361285 pwndbg.deb && apt-get install -y "$work/pwndbg.deb"
}
ghidra() {
    fetch https://github.com/NationalSecurityAgency/ghidra/releases/download/Ghidra_12.1.4_build/ghidra_12.1.4_PUBLIC_20260921.zip \
        ddac49f903da9d5bac833e5cc79395098b9c33cfd3279be5f31bd00387d2d4db ghidra.zip &&
        apt-get install -y unzip openjdk-21-jdk && unzip -q -o "$work/ghidra.zip" -d /opt &&
        ln -sf /opt/ghidra_12.1.4_PUBLIC/ghidraRun /usr/local/bin/ghidra &&
        ln -sf /opt/ghidra_12.1.4_PUBLIC/support/analyzeHeadless /usr/local/bin/analyzeHeadless
}
jadx() {
    fetch https://github.com/skylot/jadx/releases/download/v1.5.3/jadx-1.5.3.zip \
        8280f3799c0273fe797a2bcd90258c943e451fd195f13d05400de5e6451d15ec jadx.zip &&
        apt-get install -y unzip && mkdir -p /opt/jadx && unzip -q -o "$work/jadx.zip" -d /opt/jadx &&
        ln -sf /opt/jadx/bin/jadx /opt/jadx/bin/jadx-gui /usr/local/bin/
}
radare2() {
    fetch https://github.com/radareorg/radare2/releases/download/6.1.2/radare2_6.1.2_amd64.deb \
        ed5e5f1c571bcccabea71eee109edb515acb79d9603818db78d4fed03ba99d69 radare2.deb && apt-get install -y "$work/radare2.deb"
}
gadgets() {
    apt-get install -y ruby-full build-essential && gem install --no-document one_gadget seccomp-tools
}
python() {
    apt-get install -y python3-venv python3-dev build-essential && python3 -m venv /opt/lab/venv &&
        /opt/lab/venv/bin/pip install -q --upgrade pip &&
        /opt/lab/venv/bin/pip install -q pwntools angr z3-solver unicorn capstone keystone-engine frida-tools ROPgadget ropper \
            volatility3 pefile lief r2pipe pycryptodome &&
        for tool in pwn ROPgadget ropper frida frida-trace frida-ps vol; do ln -sf "/opt/lab/venv/bin/$tool" /usr/local/bin/; done &&
        printf '#!/bin/sh\nexec /opt/lab/venv/bin/python "$@"\n' > /usr/local/bin/lab-python && chmod 755 /usr/local/bin/lab-python
}
wine() { # most Windows crackmes are 32-bit, and plain "wine" only runs 64-bit programs
    dpkg --add-architecture i386 && apt-get update && apt-get install -y wine wine64 wine32:i386
}

apt-get update
while read -r kind what; do
    [ -n "$kind" ] || continue
    echo "installing $what" >> "$status"
    if [ "$kind" = apt ]; then apt-get install -y $what; else "$what"; fi
    if [ $? = 0 ]; then echo "ok $what" >> "$status"; else echo "failed $what" >> "$status"; fi
done < /tmp/lab/request.txt

# 32-bit programs need this folder. The package that makes it can't be installed together with the other compilers.
[ -d /usr/lib/gcc/x86_64-linux-gnu ] && [ ! -e /usr/include/asm ] && ln -s x86_64-linux-gnu/asm /usr/include/asm
if getent group docker > /dev/null && [ -n "$SUDO_USER" ]; then usermod -aG docker "$SUDO_USER"; fi
rm -rf "$work"
! grep -q '^failed' "$status"
