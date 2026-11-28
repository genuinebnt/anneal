"""Patch nvim-wasm's libuv WASI stub (src/wasi/stub.c) in place: replace ENOSYS functions with the
implementations in stub_extra.c (and optional extra files), raise handle limits, and fix the idle sleep."""
import pathlib, re, sys
stub = pathlib.Path(sys.argv[1])
extras = [pathlib.Path(p).read_text() for p in sys.argv[2:]]
src = stub.read_text()
if "anneal: filesystem" in src:
    print("already patched"); sys.exit(0)
names = set()
for extra in extras:
    names |= set(re.findall(r'^[a-z_][\w \*]*?\b(uv_\w+)\([^;{]*\)\s*\{', extra, re.M))
removed = []
for name in sorted(names):
    m = re.search(r'^[a-z_][\w \*]*?\b' + name + r'\([^;{]*\)\s*\{.*?^\}\n', src, re.S | re.M)
    if m:
        src = src[:m.start()] + src[m.end():]
        removed.append(name)
# WASI has no permission bits, so every file would read as mode 0 and Neovim would open it read-only: give files
# 0644 and folders 0755, as a fresh checkout has.
old = "  out->st_mode = in->st_mode;\n"
assert old in src, "wasi_stat_to_uv changed"
src = src.replace(old, old + "  if (!(out->st_mode & 0777)) out->st_mode |= S_ISDIR(in->st_mode) ? 0755 : 0644;\n", 1)
src = src.replace("#define WASI_MAX_IDLE 32", "#define WASI_MAX_IDLE 128")
src = src.replace("#define WASI_MAX_TIMER 32", "#define WASI_MAX_TIMER 1024")
src = src.replace("#define WASI_MAX_ASYNC 32", "#define WASI_MAX_ASYNC 128")
# Hooks in uv_run: prepare before polling input, check after; never sleep in UV_RUN_NOWAIT.
src = src.replace("int uv_run(uv_loop_t* arg0, uv_run_mode mode) {\n  UV__UNUSED(mode);",
                  "static int wasi_run_hooks(int which);\nstatic int wasi_poll_extra(void);\nint uv_run(uv_loop_t* arg0, uv_run_mode mode) {")
src = src.replace("  if (!did_work) {\n    usleep(1000);\n  }\n  return 0;\n}",
                  "  did_work |= wasi_poll_extra();\n  did_work |= wasi_run_hooks(1);\n  if (!did_work && mode != UV_RUN_NOWAIT) {\n    usleep(1000);\n  }\n  return 0;\n}")
src = src.replace("  for (int i = 0; i < WASI_MAX_IDLE; i++) {\n    if (wasi_idles[i].active",
                  "  did_work |= wasi_run_hooks(0);\n  for (int i = 0; i < WASI_MAX_IDLE; i++) {\n    if (wasi_idles[i].active", 1)
tail = "\n".join(extras)
tail += "\nstatic int wasi_run_hooks(int which) { return wasi_hook_run(which ? wasi_checks : wasi_prepares); }\n"
if "wasi_poll_extra_impl" not in tail:
    tail += "static int wasi_poll_extra(void) { return 0; }\n"
else:
    tail += "static int wasi_poll_extra(void) { return wasi_poll_extra_impl(); }\n"
src = src + "\n" + tail
stub.write_text(src)
print("replaced:", " ".join(removed))
missing = names - set(removed)
print("added new:", " ".join(sorted(missing)))
