This uses the Linux x64 file. Ghidra shows its addresses with `0x100000` added. The other builds have the same boxes in the same order.

## Split it into eight

`main` checks the box number and calls a function through a table at `0x4d60`. The table has eight pointers, so you have eight small jobs:

| Box | Function | Length of the output | What gives it away | Name |
| --- | --- | --- | --- | --- |
| 1 | `0x12b0` | Same as the text | `0x61707865`, the text `expa` | `chacha20` |
| 2 | `0x17a0` | 16 bytes | `0x67452301` and 64 numbers from `0xd76aa478` | `md5` |
| 3 | `0x1560` | Same as the text | Fills 256 bytes with 0 to 255, then swaps | `rc4` |
| 4 | `0x1ff0` | Multiple of 16 | 256 bytes from `63 7c 77 7b` | `aes` |
| 5 | `0x1670` | 4 bytes | `0xedb88320` | `crc-32` |
| 6 | `0x1ec0` | Multiple of 8 | `0x61c88647` and `0xc6ef3720` | `xtea` |
| 7 | `0x19c0` | 32 bytes | `0x6a09e667` and 64 numbers from `0x428a2f98` | `sha-256` |
| 8 | `0x1c80` | 20 bytes | `0x67452301`, `0xc3d2e1f0`, `0x5a827999` | `sha-1` |

## The ones that are easy to mix up

**MD5 and SHA-1** start from the same four numbers. SHA-1 has a fifth, `0xc3d2e1f0`, and its output is 20 bytes instead of 16.

**ChaCha20 and Salsa20** both start with the text `expand 32-byte k`. They rotate by different amounts: ChaCha20 by 16, 12, 8 and 7, and Salsa20 by 7, 9, 13 and 18. Look for the `rol` instructions. ChaCha20 also keeps the four constants next to each other, and Salsa20 spreads them out.

**TEA and XTEA** use the same number, `0x9e3779b9`. You won't see it here, because the compiler wrote the addition as a subtraction:

```asm
sub    edx, 0x61c88647    ; the same as adding 0x9e3779b9
...
cmp    edx, 0xc6ef3720    ; 32 times 0x9e3779b9: the last round
```

XTEA picks a part of the key with the lowest two bits of the sum, and then with bits 11 and 12. TEA doesn't pick, it uses fixed parts. In this loop you can see both picks end in `and eax, 0xc`.

**RC4** has no numbers to search for. You recognise it by its shape: a loop that fills 256 bytes with their own position, a second loop that swaps them using the key, and a third that swaps and XORs one byte of your text at a time.

## Find the changed one

The name only tells you what it should do. So compare each box with the real one.

The hashes take a minute, because a hash has no key:

```python
import hashlib, zlib

text = b"hello"
print(hashlib.md5(text).hexdigest())      # box 2
print(f"{zlib.crc32(text):08x}")          # box 5
print(hashlib.sha256(text).hexdigest())   # box 7
print(hashlib.sha1(text).hexdigest())     # box 8
```

All four match. The ciphers need a key. Boxes 1, 3 and 6 all use the address `0x3380`, where 32 bytes sit: `8f41c6d2...`. ChaCha20 uses all 32, with zeros for the counter and the nonce. RC4 and XTEA use the first 16. These three match as well.

Box 4 starts by loading 16 bytes from `0x33a0` and putting them on the stack: `3b9ad2517cf0464ee11d84a90ec25f73`. That is the AES key. Encrypt `hello` with the real AES, and you get something else.

The structure is right: ten rounds, and `and eax, 0x1b` where AES doubles a byte. So look at the table. Copy the 256 bytes at `0x3160` and compare them with the S-box in the standard. Two entries differ. `0x2f` and `0xb4` have traded places.

## Decrypt the message

Two swapped entries spoil every block, because AES looks up 200 bytes for each one. So no ready-made tool will read the message. This is a whole AES decryption in Python that takes the table as input:

```python
import sys

box = open(sys.argv[1], "rb").read()[0x3160:0x3260]
key = bytes.fromhex("3b9ad2517cf0464ee11d84a90ec25f73")
data = bytes.fromhex(open(sys.argv[2]).read())
undo = [box.index(x) for x in range(256)]


def times(a, b):
    """Multiply the way AES does."""
    total = 0
    while b:
        if b & 1:
            total ^= a
        a = (a << 1 ^ (0x11B if a & 0x80 else 0)) & 0xFF
        b >>= 1
    return total


words, rcon = [key[i : i + 4] for i in range(0, 16, 4)], 1
for i in range(4, 44):
    t = words[-1]
    if i % 4 == 0:
        t = bytes(box[x] for x in t[1:] + t[:1])
        t = bytes([t[0] ^ rcon]) + t[1:]
        rcon = times(rcon, 2)
    words.append(bytes(a ^ b for a, b in zip(words[i - 4], t)))
keys = [b"".join(words[i : i + 4]) for i in range(0, 44, 4)]

text = b""
for at in range(0, len(data), 16):
    s = [a ^ b for a, b in zip(data[at : at + 16], keys[10])]
    for n in range(9, -1, -1):
        s = [undo[s[(i - 4 * (i % 4)) % 16]] ^ keys[n][i] for i in range(16)]
        if n:
            s = [times(s[c + i], 14) ^ times(s[c + (i + 1) % 4], 11)
                 ^ times(s[c + (i + 2) % 4], 13) ^ times(s[c + (i + 3) % 4], 9)
                 for c in range(0, 16, 4) for i in range(4)]
    text += bytes(s)
print(text.rstrip(b"\0").decode())
```

Run it with the Linux file and the message:

```console
$ python3 decrypt.py constants message.txt
Well spotted. A name only tells you what to check first. The word is PANGOLIN.
```

`0x3160` is the table's address and also its place in the Linux x64 file. For another build, search the file for `63 7c 77 7b f2 6b 6f c5`.

## Try this next

Run a tool such as `capa` or FindCrypt on the program and see how many of the eight it names. Does it say anything about box 4?
