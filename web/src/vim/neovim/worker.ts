// Runs one Neovim (nvim.wasm, built by tools/nvim-wasm) in a Worker under a WASI shim. The page hands it the module,
// compiled once, and the runtime files as one tar in a SharedArrayBuffer (shared by every Neovim, never copied). Its
// stdin is a ring in another SharedArrayBuffer the page writes msgpack-RPC into; its stdout goes back to the page in
// chunks, each stamped with how many input bytes Neovim had read when it wrote them. /drill is the writable folder
// a rep runs in.
import { Directory, Fd, File, OpenDirectory, OpenFile, PreopenDirectory, WASI, wasi } from "@bjorn3/browser_wasi_shim";

export type StartMessage = {
    type: "start";
    input: SharedArrayBuffer;
    module: WebAssembly.Module;
    /** The runtime as an uncompressed tar. */
    tar: SharedArrayBuffer;
    args: string[];
    env: string[];
};

export type WorkerMessage =
    /** `read`: the input bytes Neovim had read when it wrote this chunk. */
    | { type: "out"; chunk: Uint8Array; read: number }
    | { type: "boot"; ms: number }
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
    /** Every byte read so far (the ring's head goes round; this does not). */
    read = 0;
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
        this.read += n;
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

/** The files of a tar archive (regular files and folders; GNU long names) as a tree under `root`. */
function untar(root: Directory, tar: Uint8Array) {
    const dec = new TextDecoder();
    const str = (at: number, len: number) => {
        let e = at;
        while (e < at + len && tar[e] !== 0) e++;
        return dec.decode(tar.slice(at, e)); // a copy: a decoder takes no shared memory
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
            long = dec.decode(body.slice()).replace(/\0+$/, "");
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
    const post = (msg: WorkerMessage, transfer: Transferable[] = []) => (self as unknown as Worker).postMessage(msg, transfer);
    try {
        const t0 = performance.now();
        const nvim = new Directory(new Map());
        untar(nvim, new Uint8Array(m.tar));
        const stdin = new RingIn(m.input);
        const stdout = new Sink((b) => {
            const c = b.slice();
            post({ type: "out", chunk: c, read: stdin.read }, [c.buffer]);
        });
        const stderr = new Sink((b) => post({ type: "stderr", text: new TextDecoder().decode(b) }));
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
        const inst = await WebAssembly.instantiate(m.module, { wasi_snapshot_preview1: shim.wasiImport, env });
        post({ type: "boot", ms: Math.round(performance.now() - t0) });
        const code = shim.start(inst as unknown as { exports: { memory: WebAssembly.Memory; _start: () => unknown } });
        post({ type: "exit", code });
    } catch (e) {
        post({ type: "exit", code: 1, error: String((e as Error)?.stack ?? e) });
    }
};
