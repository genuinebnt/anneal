This uses the Linux file. Ghidra shows its addresses with `0x100000` added, so `0x1024` appears as `00101024`. The Mac file has the same functions, and the table at the end has both sets of addresses.

## From the message to the check

Find the string `The vault opens. Welcome, %s.` and follow its reference into `main`. Just above it you see four steps:

1. A small function is called twice, once for each half of the serial. It turns eight hex digits into a number.
2. `_Znwm` is called with 32. That is C++ `new`, so the program makes an object of 32 bytes.
3. A function at `0xef8` gets that object. The first function to touch a new object is nearly always its constructor.
4. A function at `0x1024` gets the object, the name and the two numbers, and its result decides which message you see. Name it `open`.

## What open wants

`open` is short. It calls `0xfa0` with the name, then `0xfd4` twice:

```asm
bl   0xfa0            ; want = measure(name)
mov  w19, w0
and  w23, w0, #0x3    ; first = want % 4
mov  w2, w23
mov  w1, w20          ; the left half
bl   0xfd4            ; run(left, first)
cmp  w0, w19          ; must equal want
...
add  w2, w23, #0x1
mov  w1, w22          ; the right half
bl   0xfd4            ; run(right, first + 1)
eor  w2, w19, w20     ; want XOR left
cmp  w2, w0           ; must be equal
```

`measure` is a loop over the letters. `add w0, w0, w0, lsl #5` is a cheap way to multiply by 33, because 33 is 32 + 1. Then it XORs the letter in. The starting value is built in two halves by `mov` and `movk`: `0x1f2e3d4c`.

## The call with no name

`run` loops four times, and this is the middle of it:

```asm
and  x2, x19, #0x3             ; i % 4
ldr  x0, [x20, x2, lsl #3]     ; the i-th pointer in the vault
ldr  x2, [x0]                  ; the first field of that object
ldr  x2, [x2, #16]             ; the third entry in that table
blr  x2                        ; call it
```

Those last three lines are a **virtual call**. Whenever a C++ class has virtual functions, each object starts with a pointer to a table of them, called a **vtable**. The program doesn't know which function it will reach until it looks in the object, and neither does your disassembler. So you have to find out which objects are in the vault.

Go to the constructor at `0xef8`. It does the same thing four times:

```asm
mov  x0, #0x10
bl   _Znwm                     ; a new object of 16 bytes
mov  w1, #0xf491
movk w1, #0x2545, lsl #16
str  w1, [x0, #8]              ; its key
adrp x1, 0x1f000
add  x1, x1, #0xcd0
str  x1, [x0]                  ; its vtable
str  x0, [x19]                 ; the first place in the vault
```

Now you have the layout: the vtable pointer at 0 and the key at 8. Open each of the four tables and read its third entry.

| Place | Vtable | Third entry | What it does | Key |
| --- | --- | --- | --- | --- |
| 0 | `0x1fcd0` | `0xe7c` | `mul`: multiply | `0x2545f491` |
| 1 | `0x1fc80` | `0xe64` | `eor`: XOR | `0xc0dec0de` |
| 2 | `0x1fc58` | `0xe54` | `neg`, then `ror`: rotate left | 11 |
| 3 | `0x1fca8` | `0xe70` | `add`: add | `0x7a11ed00` |

ARM64 has no instruction to rotate left. Rotating right by minus 11 does the same thing, which is why you see a `neg` first.

## The names that were left behind

Look at the 8 bytes just before each vtable. They point to a small record about the class, and that record points to its name. Follow one and you find `4Gear`, where the 4 is the length of the name. The others are `3Pin`, `4Spin` and `6Spring`, and all four point to a parent called `7Tumbler`.

This is **RTTI**, run-time type information. Stripping a program removes the function names but not these, so in a C++ program look for them early. Ghidra has a script called RecoverClassesFromRTTIScript that does this for you.

## See it happen

You can check your table in a debugger. Start the program in one terminal, where `-g` makes it wait:

```console
$ qemu-aarch64 -L /usr/aarch64-linux-gnu -g 1234 ./vault "Ada Lovelace" 00000000-00000000
```

Then connect from a second one. The program loads at a different address each time, so ask for its entry point first. The `blr` is `0x440` bytes after it.

```console
$ gdb-multiarch ./vault
(gdb) set sysroot /usr/aarch64-linux-gnu
(gdb) target remote :1234
(gdb) info files
        Entry point: 0x7fac447d0bc0
(gdb) break *(0x7fac447d0bc0 + 0x440)
(gdb) continue
(gdb) print/x $x2 - 0x7fac447d0bc0 + 0xbc0
```

Use your own entry point in both places. The last line prints which function is about to run. For Ada it is `0xe70`, the addition in the last place, because her number leaves 3 when you divide it by 4. Type `continue` and print again, and you see it wrap round to `0xe7c`, the multiplication.

## Run it backwards

Each tumbler can be undone, so undo them from last to first:

- Add becomes subtract.
- XOR with the same key undoes itself.
- Rotate left becomes rotate right.
- Multiply by an odd number is undone by multiplying by its **inverse**, the number that gives 1 when you multiply the two and keep 32 bits. Every odd number has one. `pow(key, -1, 2**32)` finds it.

The left half has to come out as `want`, so start from `want` and go backwards. Once you know the left half, `want ^ left` is what the right half has to come out as.

```python
import sys

M = 0xFFFFFFFF
undo = [
    lambda x: x * pow(0x2545F491, -1, 2**32) & M,
    lambda x: x ^ 0xC0DEC0DE,
    lambda x: (x >> 11 | x << 21) & M,
    lambda x: (x - 0x7A11ED00) & M,
]


def back(x, first):
    for i in reversed(range(4)):
        x = undo[(first + i) % 4](x)
    return x


want = 0x1F2E3D4C
for c in sys.argv[-1].encode():
    want = (want * 33 & M) ^ c
left = back(want, want % 4)
right = back(want ^ left, want % 4 + 1)
print(f"{left:08X}-{right:08X}")
```

Save it as `keygen.py`. For `Ada Lovelace` it prints `D3256AD6-51DC45C9`, and the vault opens. Run `python3 check.py python3 keygen.py` and you have your code.

## Addresses in both files

| Function | Linux | Mac |
| --- | --- | --- |
| `main` | `0xd40` | `0x1000006b8` |
| Constructor | `0xef8` | `0x100000864` |
| `open` | `0x1024` | `0x1000007e4` |
| `measure` | `0xfa0` | `0x100000984` |
| `run` | `0xfd4` | `0x1000009ac` |
| Multiply | `0xe7c` | `0x10000092c` |
| XOR | `0xe64` | `0x100000944` |
| Rotate | `0xe54` | `0x10000095c` |
| Add | `0xe70` | `0x100000978` |

The Mac file differs in small ways. Clang builds an address with one `adr`, where GCC used `adrp` and `add`. It also gives you the address 16 bytes before the table, where the class record is, and then adds 16. The first call after `_Znwm` goes to a single `b` that jumps on to the constructor.

## Try this next

`open` stops as soon as the left half is wrong. Suppose you couldn't read the code at all and could only try serials. How many tries would the left half take at most, and how many more would you need for the right half?
