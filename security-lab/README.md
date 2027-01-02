# Security lab: virtual machines for the security guide

Scripts for a Windows PC with VMware Workstation Pro. They take on the virtual machines you already have, install what is
missing in them, build the ones you don't have, and put a challenge from the guide on the right machine.

Open PowerShell in this folder and type `.\lab help`. Start with your own machines:

```
.\lab find                                               shows every VMware machine on this PC
.\lab adopt xp    -Vmx "D:\VMs\XP\XP.vmx"                 then the same for win7 and win10
```

## Machines you already have

`adopt` asks for a sign-in of that machine, takes a snapshot, lists which tools are there and which are missing, and asks before
it installs any. It never deletes or rebuilds a machine, and it changes a machine's settings only in `seal`, `kernel` and
`join`, which ask first. It finds out by itself whether Windows is 32-bit or 64-bit.

What a machine needs: VMware Tools running in it, and an account with administrator rights **and a password**. VMware cannot
sign in without one. An encrypted machine (Windows 11 machines with a TPM are) has to be decrypted first.

Windows XP and 7 get the last tool versions that still run there. Those are downloaded on this PC and copied in, so the old
machines never need the internet. If VMware cannot get into an old machine, `.\lab cd xp` (or `win7`, `win7-32`) makes a CD image
with the same tools: attach it and run `setup.cmd`. Keep XP and 7 off the network: `.\lab seal xp`.

Windows 10 and 11 use FLARE-VM's own package list, without running its installer, because that also changes the desktop, the
firewall and Windows settings.

## Machines it can build

| Command | Makes | Disk, roughly |
| --- | --- | --- |
| `.\lab new linux` | Ubuntu 24.04 with compilers for every processor, GDB and pwndbg, Ghidra, radare2, pwntools, angr, QEMU, Docker | 45 GB |
| `.\lab new kali` | Kali with the web, network and Active Directory tools | 35 GB |
| `.\lab new malware` | `win-mal` (Windows 11 with FLARE-VM's tools, Defender off) and `remnux`, sealed together | 100 GB |
| `.\lab new kernel` | `win-target`, Windows 11 to debug the kernel of | 60 GB |
| `.\lab domain MINILAB` | A Windows domain, built by GOAD's own installer | up to 115 GB |

Nothing has to be pressed while they install, except once in `win-mal`: Microsoft Defender deletes the tools and every sample, and
Windows lets only a person switch it off. The script says when and where (two switches on one page), and then keeps it off. A build
that stops carries on when you run the same command again.

Windows comes from Microsoft as the free 90-day evaluation of Windows 11 Enterprise LTSC 2024. When it runs out the machine shuts
itself down every hour: build it again. Sign-ins are `lab` / `lab`, `kali` / `kali` and `remnux` / `malware`.

Every download is checked against a fixed SHA-256. If one no longer matches, the script stops and says so; the addresses and
sums are in `downloads.json`, `tools.json` and `guest/linux-tools.sh`.

## Malware only in the sealed pair

`win-mal` and `remnux` are on a private VMware segment that this PC is not on. There is no internet, no home network, no shared
folder and no shared clipboard. A sealed machine will not start if its settings have been opened again.

Before the first sample, prove it: start both, then `.\lab isolation win-mal`. The machine itself tries the internet and every
address of this PC, and the command fails if anything answers. Run `lab-internet` on `remnux` to give `win-mal` a pretend internet.
Afterwards `.\lab revert win-mal` goes back to the clean snapshot.

## Adding a challenge

`.\lab add <step id>` uses the id of the step in the guide. It takes a snapshot, fetches the files from their original site, and
puts them in `C:\challenges\<id>` or `~/challenges/<id>`. Solutions, flags and write-ups go into `spoilers.zip`. Steps that may
contain live malware only go to a sealed Windows machine.

Many sites need a sign-in or have no direct download. Then the page opens, and you hand over the file you got:
`.\lab add <step id> -File <path>`.

## Which exercises need an old Windows

This comes from what the exercises say about themselves. They have not been tried on each version.

| Needs | Exercises |
| --- | --- |
| 32-bit Windows, 7 or XP | `rkr-windowskernel-220` has a 32-bit driver, which 64-bit Windows can't load. It can also be solved by reading it. |
| Windows 7 | The NULL pointer bugs in `kx-hevd-early`. Windows 8 and later block that technique. |
| Easier on XP or 7 | The Lena151 lessons, and the vulnserver and Corelan exploit exercises: their steps assume the old memory layout. |
| DOSBox, on the Linux machine | `xla-ctf-2026-lactf-1986`, a 16-bit DOS program |
| Windows 10 or 11 is fine | The other reversing.kr and Root-Me Windows programs |

The scripts don't build XP or 7. Microsoft no longer offers either for download without a subscription, and `adopt` covers the ones
you have.

## Kernel debugging

`.\lab kernel win-target` turns on debugging and test signing, after a snapshot, and prints the WinDbg command. It installs HEVD, the
practice driver. Windows 10 and 11 connect over the network, Windows 7 over a serial pipe. For XP, add
`/debug /debugport=com1 /baudrate=115200` to the Windows line of `C:\boot.ini`, and give the machine a serial port that ends in a
named pipe. Linux kernel challenges run in QEMU inside the Linux machine.

## Game hacking on the real PC

Games need the real graphics card, so `.\lab pc list` and `.\lab pc install` work on this PC itself. They list first and ask, and
`.\lab pc uninstall` removes only what they installed. They leave driver signing, memory integrity, Defender and the firewall alone.

Close these tools before you play anything online: an anti-cheat may ban an account just because a debugger is open. Our own
kernel drivers are tested in `win-target`, never on the real PC.

## Files

Machines and downloads live in `%USERPROFILE%\SecurityLab`. Set `SECURITY_LAB_HOME` to keep them on another drive. The sign-ins in
`lab.json` there are encrypted for your Windows account.

`catalog.json` is the list of steps, made from the guide: `python3 make_catalog.py <site_data.json>`. Run it again when steps change.

## Tests

On Linux, as root, with PowerShell 7, Pester, Wine (with 32-bit support) and 7-Zip: `pwsh -c "Invoke-Pester security-lab/tests"`.
VMware is replaced by a stand-in there, and the scripts for the machines really run, Windows ones in Wine. What the tests can't
show is how VMware itself behaves. To try the answer file in QEMU, add `-machine pc,smbios-entry-point-type=32`: without it
Windows Setup crashes at 76%.
