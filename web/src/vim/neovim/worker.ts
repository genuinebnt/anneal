// Runs Neovim (nvim.wasm, built by tools/nvim-wasm) in a Worker under a WASI shim. Its stdin is a ring in a
// SharedArrayBuffer the page writes msgpack-RPC into; its stdout goes back to the page as raw chunks. The runtime
// files come from one gzipped tar and live in memory; /drill is the writable folder reps run in.
import { Directory, Fd, File, OpenDirectory, OpenFile, PreopenDirectory, WASI, wasi } from "@bjorn3/browser_wasi_shim";

export type StartMessage = {
    type: "start";
    input: SharedArrayBuffer;
    wasm: string;
    runtime: string;
    /** Cache Storage name; the files are kept there under their URLs, which carry their content hash. */
    cache: string;
    args: string[];
    env: string[];
};

export type WorkerMessage =
    | { type: "out"; chunk: Uint8Array }
    | { type: "boot"; marks: Record<string, number>; cached: { wasm: boolean; runtime: boolean } }
    | { type: "stderr"; text: string }
    | { type: "exit"; code: number; error?: string };

// The shim reports no rights on files and folders, so wasi-libc's access() calls everything unreadable (files open
// read-only, and Neovim's runtime search skips them). Report every right.
const ALL = (1n << 30n) - 1n;
for (const C of [OpenFile, OpenDirectory, PreopenDirectory] as unknown as { prototype: { fd_fdstat_get: () => { fdstat?: { fs_rights_base: bigint; fs_rights_inherited: bigint } } } }[]) {
    const orig = C.prototype.fd_fdstat_get;
    C.prototype.fd_fdstat_get = function (this: unknown) {
        const r = orig.call(this);
        if (r.fdstat) {
            r.fdstat.fs_rights_base = ALL;
            r.fdstat.fs_rights_inherited = ALL;
        }
        return r;
    };
}

/** Reads what the page wrote to the ring: head (read) and tail (written) indexes, then the bytes. */
class RingIn extends Fd {
    readonly ctrl: Int32Array;
    private readonly data: Uint8Array;
    constructor(buffer: SharedArrayBuffer) {
        super();
        this.ctrl = new Int32Array(buffer, 0, 2);
        this.data = new Uint8Array(buffer, 8);
    }
    fd_fdstat_get() {
        const s = new wasi.Fdstat(wasi.FILETYPE_REGULAR_FILE, 0);
        s.fs_rights_base = BigInt(wasi.RIGHTS_FD_READ);
        return { ret: 0, fdstat: s };
    }
    fd_close() {
        return 0;
    }
    fd_read(size: number) {
        let head = Atomics.load(this.ctrl, 0);
        const tail = Atomics.load(this.ctrl, 1);
        if (head === tail) return { ret: wasi.ERRNO_AGAIN, data: new Uint8Array() };
        const cap = this.data.length;
        const out = new Uint8Array(Math.min(size, cap));
        let n = 0;
        while (head !== tail && n < out.length) {
            out[n++] = this.data[head]!;
            head = (head + 1) % cap;
        }
        Atomics.store(this.ctrl, 0, head);
        return { ret: 0, data: out.subarray(0, n) };
    }
}

class Sink extends Fd {
    constructor(private readonly write: (b: Uint8Array) => void) {
        super();
    }
    fd_fdstat_get() {
        const s = new wasi.Fdstat(wasi.FILETYPE_REGULAR_FILE, 0);
        s.fs_rights_base = BigInt(wasi.RIGHTS_FD_WRITE);
        return { ret: 0, fdstat: s };
    }
    fd_write(data: Uint8Array) {
        this.write(data);
        return { ret: 0, nwritten: data.byteLength };
    }
    fd_close() {
        return 0;
    }
}

/** A preopened folder whose paths may start with "/" (Neovim passes absolute paths through). An empty path names
 *  nothing, as on a real system (the shim would answer with the folder itself, and then netrw takes every unnamed
 *  buffer for a folder listing). */
class Rooted extends PreopenDirectory {
    private s(p: string) {
        return p.replace(/^\/+/, "");
    }
    path_open(d: number, p: string, ...r: [number, bigint, bigint, number]) {
        if (p === "") return { ret: wasi.ERRNO_NOENT, fd_obj: null };
        return super.path_open(d, this.s(p), ...r);
    }
    path_filestat_get(f: number, p: string) {
        if (p === "") return { ret: wasi.ERRNO_NOENT, filestat: null };
        return super.path_filestat_get(f, this.s(p));
    }
    path_create_directory(p: string) {
        return super.path_create_directory(this.s(p));
    }
    path_unlink_file(p: string) {
        return super.path_unlink_file(this.s(p));
    }
    path_remove_directory(p: string) {
        return super.path_remove_directory(this.s(p));
    }
}

const marks: Record<string, number> = {};
const mark = (k: string) => (marks[k] = Math.round(performance.now()));

async function cached(cache: string, url: string): Promise<{ res: Response; hit: boolean }> {
    try {
        const c = await caches.open(cache);
        const hit = await c.match(url);
        if (hit) return { res: hit, hit: true };
        const res = await fetch(url);
        if (!res.ok) throw new Error(`${url}: ${res.status}`);
        await c.put(url, res.clone());
        return { res, hit: false };
    } catch {
        // no Cache Storage (an insecure origin): the network, as the browser's own cache allows
        const res = await fetch(url).catch((e) => {
            throw new Error(`${url}: ${e}`);
        });
        if (!res.ok) throw new Error(`${url}: ${res.status}`);
        return { res, hit: false };
    }
}

/** The files of a tar archive (regular files and folders; GNU long names) as a tree under `root`. */
function untar(root: Directory, tar: Uint8Array) {
    const dec = new TextDecoder();
    const str = (at: number, len: number) => {
        let e = at;
        while (e < at + len && tar[e] !== 0) e++;
        return dec.decode(tar.subarray(at, e));
    };
    let off = 0;
    let long: string | null = null;
    while (off + 512 <= tar.length) {
        const name = str(off, 100);
        if (!name) break;
        const prefix = str(off + 345, 155);
        const type = tar[off + 156];
        const size = parseInt(str(off + 124, 12).trim() || "0", 8) || 0;
        const body = tar.subarray(off + 512, off + 512 + size);
        off += 512 + Math.ceil(size / 512) * 512;
        if (type === 76) {
            long = dec.decode(body).replace(/\0+$/, "");
            continue;
        }
        if (type === 120 || type === 103) continue;
        const full = (long ?? (prefix ? `${prefix}/${name}` : name)).replace(/^\.\/?/, "").replace(/\/+$/, "");
        long = null;
        if (!full) continue;
        const parts = full.split("/");
        const leaf = parts.pop()!;
        const dir = folder(root, parts);
        if (type === 53) folder(dir, [leaf]);
        else if (type === 48 || type === 0) dir.contents.set(leaf, new File(body, { readonly: true }));
    }
}

function folder(root: Directory, parts: string[]): Directory {
    let d = root;
    for (const p of parts) {
        if (!p) continue;
        let next = d.contents.get(p);
        if (!(next instanceof Directory)) {
            next = new Directory(new Map());
            d.contents.set(p, next);
        }
        d = next as Directory;
    }
    return d;
}

self.onmessage = async (ev: MessageEvent<StartMessage>) => {
    const m = ev.data;
    if (m?.type !== "start") return;
    try {
        mark("start");
        const wasm = cached(m.cache, m.wasm);
        const runtime = await cached(m.cache, m.runtime);
        // gzipped, unless something on the way (a dev server, a proxy) already decoded it
        const raw = new Uint8Array(await runtime.res.arrayBuffer());
        const tar = raw[0] === 0x1f && raw[1] === 0x8b ? new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer()) : raw;
        mark("runtime");
        const nvim = new Directory(new Map());
        untar(nvim, tar);
        mark("fs");
        const w = await wasm;
        const module = await WebAssembly.compileStreaming(w.res);
        mark("compiled");

        const stdin = new RingIn(m.input);
        const stdout = new Sink((b) => {
            const c = b.slice();
            (self as unknown as Worker).postMessage({ type: "out", chunk: c } satisfies WorkerMessage, [c.buffer]);
        });
        const stderr = new Sink((b) => (self as unknown as Worker).postMessage({ type: "stderr", text: new TextDecoder().decode(b) } satisfies WorkerMessage));
        const dirs = { nvim, drill: new Directory(new Map()), home: new Directory(new Map()), tmp: new Directory(new Map()) };
        const pre = Object.entries(dirs).map(([name, d]) => new Rooted(name, d.contents));
        const shim = new WASI(m.args, m.env, [stdin, stdout, stderr, ...pre], { debug: false });
        // sleep on the input ring instead of spinning: a key wakes Neovim at once, and an idle drill costs no CPU
        const poll = shim.wasiImport.poll_oneoff;
        shim.wasiImport.poll_oneoff = (inPtr: number, outPtr: number, n: number) => {
            const mem = new DataView((shim.inst.exports.memory as WebAssembly.Memory).buffer);
            const sub = wasi.Subscription.read_bytes(mem, inPtr);
            if (n === 1 && sub.eventtype === wasi.EVENTTYPE_CLOCK) {
                const ms = Number(sub.timeout) / 1e6;
                const tail = Atomics.load(stdin.ctrl, 1);
                if (Atomics.load(stdin.ctrl, 0) === tail && ms > 0) Atomics.wait(stdin.ctrl, 1, tail, ms);
                new wasi.Event(sub.userdata, 0, sub.eventtype).write_bytes(mem, outPtr);
                return 0;
            }
            return poll!(inPtr, outPtr, n);
        };
        const env = { flock: () => 0, getpid: () => 1, uv_utf16_length_as_wtf8: () => 0, clock: () => 0 };
        const inst = await WebAssembly.instantiate(module, { wasi_snapshot_preview1: shim.wasiImport, env });
        mark("instantiated");
        (self as unknown as Worker).postMessage({ type: "boot", marks, cached: { wasm: w.hit, runtime: runtime.hit } } satisfies WorkerMessage);
        const code = shim.start(inst as unknown as { exports: { memory: WebAssembly.Memory; _start: () => unknown } });
        (self as unknown as Worker).postMessage({ type: "exit", code } satisfies WorkerMessage);
    } catch (e) {
        (self as unknown as Worker).postMessage({ type: "exit", code: 1, error: String((e as Error)?.stack ?? e) } satisfies WorkerMessage);
    }
};
