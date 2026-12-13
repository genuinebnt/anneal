// Neovim for the drills: the files (fetched once, kept in Cache Storage under their content hash, the module compiled
// once), one Neovim per rep (a fresh one each time, so nothing a rep does can reach the next), and the spare that
// boots while a rep runs so the next rep opens at once. A Neovim talks msgpack-RPC: requests and notifications into
// its stdin ring, responses and `redraw` events out of its stdout.
import { encode } from "@msgpack/msgpack";
import { Grid } from "./grid.ts";
import { StreamDecoder } from "./msgpack.ts";
import type { StartMessage, WorkerMessage } from "./worker.ts";
import repLua from "./rep.lua?raw";
import drillLua from "./drill.lua?raw";

/** Where the build (tools/nvim-wasm) puts Neovim; manifest.json names the files' content hashes. */
const BASE = "/nvim/";
const CACHE = "anneal-nvim";
const CAP = 1 << 20;
const ARGS = ["nvim", "--embed", "--clean", "-n", "-i", "NONE"];
const ENV = ["VIMRUNTIME=/nvim/runtime", "HOME=/home", "PWD=/drill", "XDG_CONFIG_HOME=/home/.config", "XDG_DATA_HOME=/home/.local/share", "XDG_STATE_HOME=/home/.local/state", "XDG_CACHE_HOME=/home/.cache", "TMPDIR=/tmp", "TERM=xterm-256color"];

/** Neovim can run here: the page is cross-origin isolated, so SharedArrayBuffer exists. */
export const neovimSupported = () => typeof SharedArrayBuffer !== "undefined" && globalThis.crossOriginIsolated === true;

export type Boot = {
    /** Milliseconds from the start to the files fetched (from Cache Storage or the network) and the module compiled. */
    files: number;
    compiled: number;
    cached: { wasm: boolean; runtime: boolean };
};

type Files = { module: WebAssembly.Module; tar: SharedArrayBuffer; boot: Boot };

async function cached(url: string): Promise<{ res: Response; hit: boolean }> {
    try {
        const c = await caches.open(CACHE);
        const hit = await c.match(url);
        if (hit) return { res: hit, hit: true };
        const res = await fetch(url);
        if (!res.ok) throw new Error(`${url}: ${res.status}`);
        await c.put(url, res.clone());
        return { res, hit: false };
    } catch (e) {
        if (String(e).includes(`${url}:`)) throw e;
        // no Cache Storage here: the network, as the browser's own cache allows
        const res = await fetch(url);
        if (!res.ok) throw new Error(`${url}: ${res.status}`);
        return { res, hit: false };
    }
}

let files: Promise<Files> | null = null;

/** The module and the runtime tar, fetched and compiled once a visit (from Cache Storage after the first). */
function loadFiles(): Promise<Files> {
    files ??= (async () => {
        const t0 = performance.now();
        let v = "";
        try {
            const m = (await (await fetch(`${BASE}manifest.json`, { cache: "no-cache" })).json()) as Record<string, string>;
            v = (m["nvim.wasm"] ?? "").slice(0, 16) + (m["nvim-runtime.tar"] ?? "").slice(0, 16);
        } catch {
            // offline: whatever Cache Storage has under the unversioned names
        }
        const wasm = cached(`${BASE}nvim.wasm?v=${v}`);
        const runtime = await cached(`${BASE}nvim-runtime.tar?v=${v}`);
        let raw = new Uint8Array(await runtime.res.arrayBuffer());
        // the server sends it compressed and the browser decodes it; a gzip that reached us whole is decoded here
        if (raw[0] === 0x1f && raw[1] === 0x8b) raw = new Uint8Array(await new Response(new Blob([raw]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
        const tar = new SharedArrayBuffer(raw.length);
        new Uint8Array(tar).set(raw);
        const w = await wasm;
        const fetched = performance.now() - t0;
        const module = await WebAssembly.compileStreaming(w.res);
        if (v) void caches?.open(CACHE).then(async (c) => {
            for (const req of await c.keys()) if (!req.url.endsWith(v)) void c.delete(req);
        }).catch(() => undefined);
        return { module, tar, boot: { files: Math.round(fetched), compiled: Math.round(performance.now() - t0), cached: { wasm: w.hit, runtime: runtime.hit } } };
    })();
    files.catch(() => (files = null));
    return files;
}

/** One running Neovim. */
export class NeovimHost {
    readonly grid = new Grid();
    /** Neovim answers, with the drill's Lua loaded. */
    readonly ready: Promise<void>;
    /** Milliseconds from this Neovim's start to ready. */
    readyMs = 0;
    /** Set when Neovim has stopped (it quit, or crashed): why. */
    gone: string | null = null;
    /** Called once when Neovim stops on its own. */
    onGone: ((why: string) => void) | null = null;
    /** Milliseconds from each key sent to the next consistent screen (the last 200). */
    readonly latency: number[] = [];
    private keyAt: number | null = null;
    private readonly ctrl: Int32Array;
    private readonly data: Uint8Array;
    private readonly worker: Worker;
    /** Every byte written to the ring so far. */
    private written = 0;
    private next = 1;
    private readonly pending = new Map<number, { ok: (v: unknown) => void; fail: (e: unknown) => void }>();
    private readonly flushes = new Set<() => void>();
    private readonly notes = new Map<string, (args: unknown[], read: number) => void>();
    private readonly decoder = new StreamDecoder();
    private size: [number, number];

    constructor(f: Files, cols = 100, rows = 24) {
        this.size = [cols, rows];
        const sab = new SharedArrayBuffer(8 + CAP);
        this.ctrl = new Int32Array(sab, 0, 2);
        this.data = new Uint8Array(sab, 8);
        this.worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
        const t0 = performance.now();
        this.ready = new Promise<void>((resolve, reject) => {
            const stop = (why: string) => {
                if (this.gone) return;
                this.gone = why;
                reject(new Error(why));
                for (const p of this.pending.values()) p.fail(new Error(why));
                this.pending.clear();
                this.worker.terminate();
                this.onGone?.(why);
            };
            this.worker.onmessage = (ev: MessageEvent<WorkerMessage>) => {
                const m = ev.data;
                if (m.type === "out") this.decoder.push(m.chunk, (msg) => this.message(msg as unknown[], m.read));
                else if (m.type === "stderr") console.debug("nvim:", m.text);
                else if (m.type === "exit") stop(m.error ?? (m.code === 0 ? "Neovim quit" : `Neovim stopped (${m.code})`));
                else if (m.type === "boot")
                    void this.attach().then(() => {
                        this.readyMs = Math.round(performance.now() - t0);
                        resolve();
                    }, (e) => stop(String((e as Error)?.message ?? e)));
            };
            this.worker.onerror = (e) => stop(e.message || "Neovim's worker failed");
        });
        this.ready.catch(() => undefined);
        const msg: StartMessage = { type: "start", input: sab, module: f.module, tar: f.tar, args: ARGS, env: ENV };
        this.worker.postMessage(msg);
    }

    private async attach() {
        const [cols, rows] = this.size;
        await this.request("nvim_ui_attach", [cols, rows, { rgb: true, ext_linegrid: true }]);
        await this.request("nvim_exec_lua", [`_G.Rep = (function()\n${repLua}\nend)()`, []]);
        await this.request("nvim_exec_lua", [drillLua, []]);
    }

    /** Writes to Neovim's stdin; returns the total written once these bytes are in. */
    private push(bytes: Uint8Array): number {
        if (this.gone) return this.written;
        let tail = Atomics.load(this.ctrl, 1);
        for (let i = 0; i < bytes.length; i++) {
            this.data[tail] = bytes[i]!;
            tail = (tail + 1) % CAP;
        }
        Atomics.store(this.ctrl, 1, tail);
        Atomics.notify(this.ctrl, 1);
        this.written += bytes.length;
        return this.written;
    }

    request<T = unknown>(method: string, params: unknown[] = []): Promise<T> {
        if (this.gone) return Promise.reject(new Error(this.gone));
        const id = this.next++;
        this.push(encode([0, id, method, params]));
        return new Promise<T>((ok, fail) => this.pending.set(id, { ok: ok as (v: unknown) => void, fail }));
    }

    /** Sends a notification; returns the input total once it is in (see `onNotify`'s `read`). */
    notify(method: string, params: unknown[] = []): number {
        return this.push(encode([2, method, params]));
    }

    /** Runs Lua in Neovim and returns its result. */
    lua<T = unknown>(code: string, ...args: unknown[]): Promise<T> {
        return this.request<T>("nvim_exec_lua", [code, args]);
    }

    /** Types keys (Vim notation), as if at the keyboard; returns the input total once they are in. */
    input(keys: string): number {
        this.keyAt ??= performance.now();
        return this.notify("nvim_input", [keys]);
    }

    /** A mouse button pressed and let go on a cell; returns the input total once it is in. */
    click(row: number, col: number): number {
        this.notify("nvim_input_mouse", ["left", "press", "", 0, row, col]);
        return this.notify("nvim_input_mouse", ["left", "release", "", 0, row, col]);
    }

    resize(cols: number, rows: number) {
        if (this.size[0] === cols && this.size[1] === rows) return Promise.resolve();
        this.size = [cols, rows];
        return this.request("nvim_ui_try_resize", [cols, rows]);
    }

    /** Called after every `flush` (the screen is consistent); returns the unsubscribe. */
    onFlush(fn: () => void): () => void {
        this.flushes.add(fn);
        return () => this.flushes.delete(fn);
    }

    /** Handles Neovim's `rpcnotify(chan, name, ...)` (one handler a name). `read` is the input total Neovim had read
     *  when it sent it: everything written up to there has been taken in. Returns the unsubscribe. */
    onNotify(name: string, fn: (args: unknown[], read: number) => void): () => void {
        this.notes.set(name, fn);
        return () => {
            if (this.notes.get(name) === fn) this.notes.delete(name);
        };
    }

    /** Stops this Neovim. */
    dispose() {
        if (this.gone) return;
        this.gone = "closed";
        this.onGone = null;
        this.worker.terminate();
    }

    private message(msg: unknown[], read: number) {
        const kind = msg[0];
        if (kind === 1) {
            const p = this.pending.get(msg[1] as number);
            this.pending.delete(msg[1] as number);
            if (!p) return;
            if (msg[2]) p.fail(new Error(String(Array.isArray(msg[2]) ? msg[2][1] : msg[2])));
            else p.ok(msg[3]);
        } else if (kind === 2) {
            if (msg[1] === "redraw") {
                if (!this.grid.apply(msg[2] as unknown[])) return;
                for (const f of this.flushes) f();
                if (this.keyAt !== null) {
                    this.latency.push(performance.now() - this.keyAt);
                    if (this.latency.length > 200) this.latency.shift();
                    this.keyAt = null;
                }
            } else this.notes.get(msg[1] as string)?.(msg[2] as unknown[], read);
        } else if (kind === 0) {
            // Neovim asking the page something (rpcrequest): nothing here answers; say so rather than hang
            this.push(encode([1, msg[1], "no handler", null]));
        }
    }
}

/** The drills' Neovims: a fresh one for every rep, and a spare booting for the next. */
class Pool {
    private spare: Promise<NeovimHost> | null = null;
    /** How the files were loaded (for measuring). */
    boot: Boot | null = null;
    /** Milliseconds the last rep waited for its Neovim (0 when the spare was ready). */
    lastWait = 0;
    /** Neovims started this visit. */
    started = 0;

    private boot1(): Promise<NeovimHost> {
        const p = loadFiles().then(async (f) => {
            this.boot = f.boot;
            const h = new NeovimHost(f);
            this.started++;
            await h.ready;
            return h;
        });
        p.catch(() => undefined);
        return p;
    }

    /** Starts the spare (a call from the Vim area, so the first drill opens at once). */
    warm() {
        if (!neovimSupported()) return;
        this.spare ??= this.boot1();
    }

    /** A fresh Neovim for a rep, and the next one booting. */
    async take(): Promise<NeovimHost> {
        if (!neovimSupported()) throw new Error("not cross-origin isolated");
        const t0 = performance.now();
        let p = this.spare ?? this.boot1();
        this.spare = null;
        let h = await p.catch(() => null);
        // a spare that died while it waited (or never started): one more try
        if (!h || h.gone) {
            p = this.boot1();
            h = await p;
        }
        this.spare = this.boot1();
        this.lastWait = Math.round(performance.now() - t0);
        return h;
    }
}

let pool: Pool | null = null;

/** The drills' Neovims. Call `neovim().warm()` early (the Vim area does) so a drill opens without waiting. */
export function neovim(): Pool {
    if (!pool) {
        pool = new Pool();
        // its numbers, for measuring from a test or the console
        Object.defineProperty(globalThis, "__annealNeovim", { value: pool, configurable: true });
    }
    return pool;
}
