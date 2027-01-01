# Does it exist already?

The owner's rule (1 January 2027): "First check if exists before inventing". One entry per planned challenge: what was searched for, what was found, and what was decided. Links were read through search results or page copies, because the build machine can't open most of these sites.

## Level 1

**C01 Hello, registers.** Match C to assembly, predict registers. *Searched:* picoCTF register challenges, "match C to assembly" exercises, beginner GDB labs. *Found:* picoCTF "Bit-O-Asm 1 to 4" and "GDB baby step 1 to 4" (what is in `eax`), [Harvard CS61 assembly exercises](https://cs61.seas.harvard.edu/site/2025/AsmEx/), [pwn.college Software Introspection](https://pwn.college/computing-101/introspecting/). *Decision:* use those, don't build.

**C02 Mirror.** Recognise `if`, `for`, `while` and `switch`, and write them back as C. *Searched:* assembly-to-C puzzles, decompilation practice, matching games. *Found:* CS61 exercise ASM-4 asks which of four functions holds a `for`, a `switch`, an `if` and a `while`; [Carleton CS208 assembly-to-C puzzles](https://cs.carleton.edu/faculty/tamert/courses/cs208-f23/assignments/a4) (six x64 functions, checked by compiling your C in Compiler Explorer); [Decomp Academy](https://decomp-academy.dev) (250 or more lessons with an automatic checker, but for PowerPC). *Decision:* use those, don't build. *Not checked:* that Carleton's download link still works.

**C03 Number guess.** Read a random number out of a running game. *Searched:* GDB challenges with random values in memory. *Found:* [pwn.college Debugging Refresher](https://pwn.college/computing-101/debugging-refresher/), levels 2 to 5: a random register, a random value on the stack, then a series of them. *Decision:* use it, don't build.

**C04 Four doors.** One crackme idea with less and less help. *Searched:* graded crackme sets, sets built for several systems. *Found:* [IOLI crackmes, rebuilt](https://github.com/itwaseasy/IOLI-crackmes-rebuilt): ten levels with source, ready-made for Linux and Windows on x86, x64 and ARM64 and for both kinds of Mac. 0x07 and 0x09 are stripped. *Decision:* use it, don't build. *Gap left:* none of them is optimised.

**boss1 Night shift.** One stripped program that mixes the level's skills. *Searched:* beginner multi-stage crackmes, course final challenges, maze and debugger combinations. *Found:* single-skill sets such as [Akinmoldun/crackme](https://github.com/Akinmoldun/crackme) (five levels, x64 Linux only, ends at a bytecode machine, so too hard for here). Nothing that mixes a byte check, a value only visible at run time and a grid in one easy program for Windows, Linux and Mac. Three GitHub repositories couldn't be read: `reverse-engineering-fundamentals`, `Reverse-Engineering-C-challenges` and `re-lab`. *Decision:* build.

## Levels 2 to 8 and the tracks

Searched on 1 January 2027. "Read" means the exercise page itself was read. "Listed" means it came up in search or was already the curriculum's stand-in, and wasn't opened. No download was tested. Read the page before you swap a "listed" one in.

### Use the existing one (32)

| Ours | Use instead | How sure |
| --- | --- | --- |
| C05 Calling card | [Microsoft's calling conventions exercise](https://learn.microsoft.com/en-nz/archive/blogs/ntdebugging/debug-fundamentals-exercise-3-calling-conventions): five x86 listings to name. Answers are on the same page. For x64, compare GCC and MinGW output yourself | Read |
| C06 Serial No. 7 | [Yuri's Simple Keygen](https://crackmes.one/crackme/5c2acb8933c5d46a3882b8d4) | Listed |
| C07 Minefield | [Sam Bowne's Minesweeper project](https://samsclass.info/126/proj/mine.htm), which has the game to download. Its script is Python 2 | Read |
| C08 Bitbox | picoCTF "Keygenme" (2022) | Listed |
| C09 Same code, three chips | [IOLI rebuilt](https://github.com/itwaseasy/IOLI-crackmes-rebuilt): solve one level on x86, x64 and ARM64 side by side | Read |
| C10 Roster | [GCC and G++ reversing training](https://github.com/NDXDeveloper/reverse-engineering-gcc-gpp-training) chapter 25 (custom file format), then Bomb Lab phase 6 for the list | Overview read |
| C11 Zoo | The same training, chapters 17 and 22 (C++ classes and plugins) | Overview read |
| C13 Gopher 101 | The same training, chapter 34 (Go) | Overview read |
| C15 Gopher 201 | [gopher-archive](https://dev.to/kkrypt0nn/reversing-a-go-stripped-binary-3491), a stripped Go crackme, no goroutines. The page is a full solution | Read |
| C16, C17 Form1 | Existing VB6 crackmes, native and P-code. We have no VB6 compiler | Listed |
| C18 Rusty lock | The training's chapter 33, then ApoorvCTF 2026 "A Golden Experience" | Overview read, listed |
| C19 Onion skin | Root-Me "ELF x86 - Packed", then the training's chapter 29 | Listed, overview read |
| C22 Quiet visitor | [University of Maryland lab on function hashing](https://hacs408e.umd.edu/labs/week-07/lab-2), safe to run | Read |
| C23 Three boxes | [z3 and angr workshop](https://github.com/sam-b/z3_and_angr_binary_analysis_workshop) | Listed |
| C24 Tiny CPU | [MalwareTech VM 1](https://malwaretech.com/labs/virtualization/vm1), then [pwn.college Yan85](https://pwn.college/cse466-f2025/reverse-engineering/), 16 challenges on one invented machine | Read |
| C25 Weak dice | [pwn.college random number generators](https://pwn.college/cryptomania/prngs/) | Listed |
| C26 Fog | [how2rev flattening exercises](https://how2rev.github.io/pages/C03/cff.html), two programs. Neither asks for a script, so ask for one in the step | Read |
| C28 Hello, ring 0 | [pwn.college Kernel Security](https://pwn.college/system-security/kernel-security) | Listed |
| C30 Slab party | [PAWNYABLE, Holstein v3](https://h0mbre.github.io/PAWNYABLE_UAF_Walkthrough) on x64, then [HeroCTF 2025's ARM kernel task](https://nouxia7.github.io/nouxia-notes/posts/arm-kernel-rop-heroctf-2025) | Listed |
| C32 Cartridge | [CPU Adventure](https://github.com/koriakin/cpuadventure), an unknown processor running a text game | Listed |
| C34 White box | [Deadpool](https://www.github.com/SideChannelMarvels/Deadpool/wiki) and its RHme3 task | Listed |
| C35 Boot first | [Midnight Sun 2019 hfs-mbr](https://daniellimws.github.io/ctfs/midnight-sun-quals-19/hfs-mbr/2019-04-08-hfs-mbr) or [247CTF's flag bootloader](https://vkkkv.github.io/wp/247CTF/247CTF-the-flag-bootloader) | Listed |
| C37 Packet post | Pwn Adventure 3 | Listed |
| C38 Guest code | AssaultCube, and [LiveOverflow on LD_PRELOAD](https://rosetta.to/u/liveoverflow/hooking-on-linux-with-ld-preload-pwn-adventure-3) | Listed |
| C39 Referee | [UltimateAntiCheat](https://github.com/AlSch092/UltimateAntiCheat), already the next step. [sentinel](https://github.com/SakthiS-oss/sentinel) is a smaller start: three checks on Linux | Listed, read |
| C20 Speedrunner | [re-dojo Lab 10](https://github.com/deavers/re-dojo), a small game that checksums its own code and hides its values in memory. Source only, builds on Windows with its `build_all.bat`. Then TryBypassMe on crackmes.one, a shooter with an anti-cheat that gets stronger each level | README read, its lab source not. Build it before relying on it |
| C40 Watchtower | [donnaskiez/ac](https://github.com/donnaskiez/ac) | Listed |
| C41 Paper trail | [MalwareTech Multistage 1](https://malwaretech.com/labs/multistage/), harmless | Read |
| C42 Nesting dolls | Malwarebytes CrackMe 3 | Listed |
| C43 Lost and found | The training's chapter 27, harmless, with a decryptor to write. Then [Flare-On 9 "encryptor"](https://services.google.com/fh/files/misc/09-encryptor.pdf) | Overview read, listed |
| C45 Sector zero | Flare-On 5 number 12, a boot disk that takes over the disk interrupt and hides data. Much harder than ours would have been. Its [solution slides](https://docs.google.com/presentation/d/1Ycd0r-7ftUTRAWanOAYun6nkEaZIU1SUI1dIBxZ-EVg/htmlpresent) don't link the disk image | Read |
| C46 Scoreboard | [Cyberstakes 2018 "Protocol"](https://starfleetcadet75.github.io/posts/cyberstakes-2018-protocol): a capture and a server, write the client. The page is a full solution, so link the files only | Read |

### Nothing good found, so built (3)

- **C12 Vault door** (ARM64 C++ keygenme). Found Root-Me's 32-bit ARM crackme and picoCTF's ARM listings, but no C++ keygenme for ARM64. Built: `vault/`.
- **C14 Ferris wheel** (Rust errors in assembly). Found articles by [Check Point](https://research.checkpoint.com/2023/rust-binary-analysis-feature-by-feature/) and others, and Rust crackmes, but nothing that makes you predict which error path an input takes. PascalCTF 2026's [Curly Crab](https://frederik353.github.io/writeups/ctfs/pascal-26/curly-crab/) is a Rust program, but its writeup treats the error paths as noise, and it links no download. Built: `ferris/`.
- **C21 Tell me your constants** (name eight ciphers). Found challenges with one altered cipher each, and [lecture notes](https://github.com/nullteilerfrei/reversing-class/blob/master/lecture-notes/reversing-class.md) that use live malware. [CREBench](https://arxiv.org/html/2604.03750v1) has 48 ciphers in stripped programs with their constants hidden, not altered, and no hashes: good for more practice. Built: `constants/`.

### First marked to build, then filled with existing ones (3)

These came from searches. Nobody has opened the lab pages yet, so check each before relying on it.

- **C29 Hide and seek.** [Malicious Drivers and Rootkits Analysis](https://tryhackme.com/room/maliciousdriversandrootkitsanalysis) on TryHackMe, then CyberDefenders "Seized". Nothing found asks you to write the detector, so that part is a follow-up.
- **C33 Patch Tuesday.** PentesterLab's [CVE exercises with the number hidden](https://pentesterlab.com/exercises/cve-2018-xx34), which may need the paid plan, and the free [CVE North Stars](https://cve-north-stars.github.io/docs/Patch-Diffing) course. Nothing free found ends with triggering the bug in the old build.
- **C44 Cuckoo.** CyberDefenders [GateBreak](https://cyberdefenders.org/blueteam-ctf-challenges/gatebreak/) and [MacLock](https://cyberdefenders.org/blueteam-ctf-challenges/maclock/), if their pages confirm that they are macOS cases.

### Bosses

- **Level 2:** the CMU Bomb Lab is already in the level and does this job: six mixed phases in one program. Use it, no boss2.
- **Levels 3 to 8:** Genuine decided on 2027-01-01 to use existing challenges only for packers, deobfuscation, kernel exploitation and combined exercises. So C27, C31 and C36 are not built, and these take the bosses' places: rkr-simplevm-240 (3), Malwarebytes CrackMe 3 (4), DEF CON 2023 "ifuckup" (5), crackmes.one 2026 "flipvm" (6), DiceCTF 2025 "oboe" (7), DEF CON 2024 "walker" with a written report (8). A first search for one small program that needs unpacking, reversing, crypto and exploitation found only large ones, such as [Hexacon 2022](https://www.robertxiao.ca/hacking/hexacon-2022/).
