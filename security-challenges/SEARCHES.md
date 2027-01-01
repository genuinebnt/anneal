# Does it exist already?

The owner's rule (1 January 2027): "First check if exists before inventing". One entry per planned challenge: what was searched for, what was found, and what was decided. Links were read through search results or page copies, because the build machine can't open most of these sites.

## Level 1

**C01 Hello, registers.** Match C to assembly, predict registers. *Searched:* picoCTF register challenges, "match C to assembly" exercises, beginner GDB labs. *Found:* picoCTF "Bit-O-Asm 1 to 4" and "GDB baby step 1 to 4" (what is in `eax`), [Harvard CS61 assembly exercises](https://cs61.seas.harvard.edu/site/2025/AsmEx/), [pwn.college Software Introspection](https://pwn.college/computing-101/introspecting/). *Decision:* use those, don't build.

**C02 Mirror.** Recognise `if`, `for`, `while` and `switch`, and write them back as C. *Searched:* assembly-to-C puzzles, decompilation practice, matching games. *Found:* CS61 exercise ASM-4 asks which of four functions holds a `for`, a `switch`, an `if` and a `while`; [Carleton CS208 assembly-to-C puzzles](https://cs.carleton.edu/faculty/tamert/courses/cs208-f23/assignments/a4) (six x64 functions, checked by compiling your C in Compiler Explorer); [Decomp Academy](https://decomp-academy.dev) (250 or more lessons with an automatic checker, but for PowerPC). *Decision:* use those, don't build. *Not checked:* that Carleton's download link still works.

**C03 Number guess.** Read a random number out of a running game. *Searched:* GDB challenges with random values in memory. *Found:* [pwn.college Debugging Refresher](https://pwn.college/computing-101/debugging-refresher/), levels 2 to 5: a random register, a random value on the stack, then a series of them. *Decision:* use it, don't build.

**C04 Four doors.** One crackme idea with less and less help. *Searched:* graded crackme sets, sets built for several systems. *Found:* [IOLI crackmes, rebuilt](https://github.com/itwaseasy/IOLI-crackmes-rebuilt): ten levels with source, ready-made for Linux and Windows on x86, x64 and ARM64 and for both kinds of Mac. 0x07 and 0x09 are stripped. *Decision:* use it, don't build. *Gap left:* none of them is optimised.

**boss1 Night shift.** One stripped program that mixes the level's skills. *Searched:* beginner multi-stage crackmes, course final challenges, maze and debugger combinations. *Found:* single-skill sets such as [Akinmoldun/crackme](https://github.com/Akinmoldun/crackme) (five levels, x64 Linux only, ends at a bytecode machine, so too hard for here). Nothing that mixes a byte check, a value only visible at run time and a grid in one easy program for Windows, Linux and Mac. Three GitHub repositories couldn't be read: `reverse-engineering-fundamentals`, `Reverse-Engineering-C-challenges` and `re-lab`. *Decision:* build.
