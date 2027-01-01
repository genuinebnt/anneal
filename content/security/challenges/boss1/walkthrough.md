This uses the Linux x64 build. The other builds have the same three functions in the same order, and the table under "The safe" has their addresses.

## Find the rooms

You know one message the program prints, so start there. In Ghidra, open Window, then Defined Strings, find `The reader blinks red.` and follow its reference. You land in `main`.

`main` prints something, calls a small function, tests the result, and repeats. That small function is used for every question. It prints a prompt, calls `fgets` and cuts off the line ending. Name it `read_line`. What's left is one call per room, and you can name those `badge`, `safe` and `walk`.

Naming first pays off because you now have three short problems instead of one long one.

## The badge

`badge` asks for 8 characters, then loops over them. Here is the middle of the loop:

```asm
movzx  edx, BYTE PTR [rbx+rax*1]   ; the letter
mov    esi, eax
and    esi, 0x3                    ; its position, modulo 4
cmp    esi, 0x2
je     flip                        ; 2: not edx
lea    ecx, [rdx-0x5]              ; 3: take away 5
jg     compare
mov    ecx, edx
xor    ecx, 0x21                   ; 0: XOR with 0x21
add    edx, 0x7                    ; 1: add 7
```

That is a `switch` on the position, modulo 4. The compiler turned it into comparisons because there are only four cases. The Mac x64 build uses a jump table for the same `switch`, so compare the two if you have time.

Each result is compared with a byte from a table of eight: `4e 7e 93 69 48 6e 97 6f`. Every case can be undone, so run them backwards:

```python
table = bytes.fromhex("4e7e9369486e976f")
undo = [lambda c: c ^ 0x21, lambda c: c - 7, lambda c: ~c, lambda c: c + 5]
print("".join(chr(undo[i % 4](c) & 0xff) for i, c in enumerate(table)))
```

It prints `owlnight`.

## The safe

There is nothing to find in the file this time. The function calls `time`, scrambles the result, and keeps the remainder after dividing by 10,000,000:

```asm
imul   ebx, eax, 0x9e3779b1        ; a mask, kept in ebx
...
imul   edx, edx, 0x989680          ; 0x989680 is 10,000,000
sub    eax, edx                    ; eax is now the number
xor    eax, ebx                    ; and now it is hidden
mov    DWORD PTR [rsp+0xc], eax
```

If you wait for the prompt and then look at the stack, you find the hidden value and not the number. So stop one instruction earlier, on the `xor`. Ghidra shows its address as `001013ac`, which is `0x13ac` bytes into the file. GDB loads the program at `0x555555554000`, and the two add up:

```console
(gdb) starti
(gdb) break *(0x555555554000 + 0x13ac)
(gdb) continue
(gdb) print $eax
```

Type the badge when it asks. The program stops at the breakpoint and the last line prints tonight's number. Continue, and type it in.

You could also have stopped later, because the mask is still in `ebx`. XOR the hidden value with it and you get the same number. Many real programs hide scores and keys in memory in this way.

The same spot in every build:

| Build | Address of the XOR | Number is in |
| --- | --- | --- |
| Linux x64 | `0x13ac` | `eax` |
| Linux x86 | `0x142c` | `ecx` |
| Linux ARM64 | `0xd98` | `w0` |
| Windows x64 | `0x1400016c2` | `edx` |
| Windows x86 | `0x401706` | `ecx` |
| Mac ARM64 | `0x1000018ec` | `w8` |
| Mac x64 | `0x1000018e8` | `ecx` |

The Linux addresses count from the start of the file. The Windows and Mac ones are where the program asks to be loaded. If the system moves it, add the same distance to both.

## The hall

`walk` wants exactly 16 characters. Each one is `u`, `d`, `l` or `r`, and changes one of two counters by one. Both must stay between 0 and 7, so you are on an 8 by 8 grid. You start at 0, 0 and must end at 7, 7.

After each step it loads one byte, picked by the row, and tests one bit, picked by the column. The bytes are `70 16 c2 da d2 d7 d1 dc`. Print them in binary:

```text
01110000
00010110
11000010
11011010
11010010
11010111
11010001
11011100
```

A 1 stops you. Only one way through takes 16 steps: `drrdrrrddlddrrdr`.

## The code

Give all three answers in one run:

```text
You are out. Your code is NIGHT-OWL-CLOCKS-OUT
```

The text is stored encoded, and the key is a hash of your badge and your walk. That's why a patched copy prints nonsense.

## Try this next

Win the safe without a debugger. The number depends only on the time in seconds, so a script that copies the scrambling can work it out as the program starts. Then ask yourself what the program should have used instead of the clock.
