This uses the Linux x64 file. Ghidra shows its addresses with `0x100000` added, so `0xc610` appears as `0010c610`. The other builds have the same source, so the lines and columns are the same in all of them.

## Let the program draw the map

Give it a ticket with a bad cabin:

```text
$ ./ferris Ada:30:cat:3
thread 'main' (4242) panicked at ferris.rs:81:51:
called `Result::unwrap()` on an `Err` value: ParseIntError { kind: InvalidDigit }
```

Rust stores the place of every possible panic in the program, even in a stripped one. Each place is a small record:

| Offset | Size | What |
| --- | --- | --- |
| 0 | 8 | Pointer to the file name |
| 8 | 8 | Length of the file name |
| 16 | 4 | Line |
| 20 | 4 | Column |

Find the text `ferris.rs`. It's at `0x43020`, straight in front of another text, because Rust strings carry their length and have no zero at the end. Its references lead to 14 records in a row, starting at `0x53850`. Now follow the references to each record. They lead to the code that panics, and the jump that goes there is the check.

| Place | Function | Check | A ticket can reach it |
| --- | --- | --- | --- |
| `45:37` | `badge` | The name has a first letter | Yes: `:30:7:3` |
| `46:18` | `badge` | A cut falls between two letters | Yes: `Zoé:30:7:3` |
| `51:17` | `room_left` | The cabin is below 16 | Yes: `Ada:30:16:3` |
| `51:31` | `room_left` | The cabin has a limit | Yes: `Ada:30:13:3` |
| `52:5` | `room_left` | The limit covers the rider | Yes: `Ada:60:3:3` |
| `57:5` | `speed` | The divisor isn't 0 | Yes: `Ada:30:7:5` |
| `57:24` | `speed` | The sum fits in 32 bits | No |
| `57:25` | `speed` | The product fits in 32 bits | No |
| `62:5` | `echo` | The counter fits in 32 bits | No |
| `62:11` | `echo` | The bell isn't in use | Yes: `anna:30:7:3` |
| `67:26` | `ring` | The bell isn't in use | No |
| `68:5` | `ring` | The counter fits in 32 bits | No |
| `81:51` | `main` | The cabin is a number | Yes: `Ada:30:cat:3` |
| `86:94` | `main` | The bell isn't in use | No |

The function names are in `ferris-names`. In `ferris` you give them your own.

## Errors that don't panic

Two endings have no place, because the program returns an error instead of panicking. They come from the function at `0xbaf0`, which splits the ticket at each `:` (`0x3a`).

It returns a `Result`. Either it holds the ticket, or it holds the reason there isn't one. In memory there is no separate flag to say which. This is what the caller does at `0xc109`:

```asm
mov    r12, [rsp+0x8]     ; the pointer to the name
test   r12, r12
jne    ride               ; not 0: this is a ticket
movzx  eax, BYTE PTR [rsp+0x10]   ; 0: this is the reason
```

A Rust reference is never 0, so the compiler uses 0 in that field to mean "error". This is called a **niche**, and you'll see it everywhere in Rust. The reasons are 0 (`Torn`) and 1 (`TooYoung`).

Fewer than four parts gives you the first: `Ada:30:7`. An age under 12 gives you the second: `Ada:9:7:3`. An age that isn't a number counts as 0, so it also ends as `TooYoung`.

## The name

`badge` is at `0xc4f0`. It starts with `test rdx, rdx`, where `rdx` is the length of the name. An empty name has no first letter, so `:30:7:3` stops here.

Then it cuts the name to three bytes, and there is a strange check before the cut:

```asm
cmp    BYTE PTR [rsi+rcx*1], 0xbf
jle    panic
```

`rcx` is where the cut falls. The compare is signed, so it catches the bytes `0x80` to `0xbf`. In UTF-8 those are the second, third and fourth bytes of a letter. So the program stops when the cut would split a letter. `é` takes two bytes, and in `Zoé` they are the third and fourth.

## The cabin

`room_left` at `0xc610` has three checks in a dozen instructions:

```asm
cmp    rdi, 0xf
ja     bounds             ; cabin 16 or higher
cmp    rdi, 0xd
je     none               ; cabin 13
lea    rax, [rip+0x369dc] ; the limits, at 0x43000
movzx  eax, WORD PTR [rax+rdi*2]
movzx  ecx, sil
add    ecx, 0x28          ; age + 40
cmp    ax, cx
jb     overflow           ; the limit is smaller
```

The first is a bounds check, and you'll see one at almost every array in Rust.

The second is an `unwrap` on an `Option`. In the source every cabin has an optional limit. A limit is never 0, so again there's no flag, and a 0 in the table means `None`. The compiler knows the table and saw that only entry 13 is 0, so it compares the cabin number instead of loading the value.

The third is there because this program was built with overflow checks. Read the 16 limits, and all are 260 or more except cabin 3, with 95. So anyone over 55 stops there: `Ada:60:3:3`.

## The speed

`speed` at `0xc5c0` multiplies the turns by 5, adds the cabin, and keeps the lowest 5 bits. If the result is 0, it would divide by 0. In cabin 7 with 5 turns, 5 * 5 + 7 is 32, so `Ada:30:7:5` stops.

The two checks before that can never fail. `main` reads the turns as a number up to 255, so the product and the sum are far too small to overflow. The compiler looked at this function by itself and couldn't know that.

## The bell

`ring` at `0xc420` and `echo` at `0xbf10` start in the same way:

```asm
cmp    QWORD PTR [rdi], 0x0
jne    already_borrowed
mov    QWORD PTR [rdi], 0xffffffffffffffff
```

This is a `RefCell`, a value that checks while the program runs that nobody else is using it. The first field counts the users, and -1 means that somebody is changing it.

`ring` sets it to -1. Then it compares the last letter of the name with the first, and if they are equal it calls `echo` before giving the bell back. `echo` finds -1 and stops. So any name that starts and ends with the same letter works. `Ada` doesn't, because `A` and `a` are different letters, but `anna` does.

## The code

```text
Ada:30:7
Ada:9:7:3
:30:7:3
Zoé:30:7:3
Ada:30:cat:3
Ada:30:16:3
Ada:30:13:3
Ada:60:3:3
Ada:30:7:5
anna:30:7:3
```

Save these as `tickets.txt` and run `python3 check.py tickets.txt ./ferris`.

In a real Rust program you can use the same records to find your way. They tell you the names of the source files, and often the libraries and their versions, before you have read any code.

## Try this next

List the places in some other Rust program you have, for example `ripgrep`. Search for the text `.rs` and see which libraries it was built from.
