// The one Neovim the page keeps running for drills: started when the Vim area opens, kept between reps and lessons
// (a rep resets it, as tools/vim/run_reps.lua does between reps), and talked to over msgpack-RPC: requests and
// notifications into its stdin ring, responses and `redraw` events out of its stdout.
import { ExtensionCodec, decode, decodeMultiStream, encode } from "@msgpack/msgpack";
import { Grid } from "./grid.ts";
import type { StartMessage, WorkerMessage } from "./worker.ts";
import drillLua from "./drill.lua?raw";

/** Where the build (tools/nvim-wasm) puts Neovim; manifest.json names the files' content hashes. */
const BASE = "/nvim/";
const CAP = 1 << 20;

// Neovim's Buffer, Window and Tabpage handles are msgpack extensions holding an integer.
const codec = new ExtensionCodec();
for (const type of [0, 1, 2]) codec.register({ type, encode: () => null, decode: (data) => decode(data) as number });

export type Boot = {
    /** Milliseconds from the start to: the runtime unpacked, the files laid out, the module compiled, Neovim answering. */
    runtime: number;
    fs: number;
    compiled: number;
    ready: number;
    cached: { wasm: boolean; runtime: boolean };
};

export class NeovimHost {
    readonly grid = new Grid();
    readonly ready: Promise<void>;
    boot: Boot | null = null;
    error: string | null = null;
    /** Milliseconds from each key sent to the next consistent screen (the last 200), for the drill's own numbers. */
    readonly latency: number[] = [];
    private keyAt: number | null = null;
    private readonly ctrl!: Int32Array;
    private readonly data!: Uint8Array;
    private readonly worker!: Worker;
    private next = 1;
    private readonly pending = new Map<number, { ok: (v: unknown) => void; fail: (e: unknown) => void }>();
    private readonly flushes = new Set<() => void>();
    private readonly notes = new Map<string, (args: unknown[]) => void>();
    private size: [number, number];

    constructor(cols = 100, rows = 24) {
        this.size = [cols, rows];
        if (!neovimSupported()) {
            this.error = "the page is not cross-origin isolated, so it has no SharedArrayBuffer";
            this.ready = Promise.reject(new Error(this.error));
            this.ready.catch(() => undefined);
            return;
        }
        const sab = new SharedArrayBuffer(8 + CAP);
        this.ctrl = new Int32Array(sab, 0, 2);
        this.data = new Uint8Array(sab, 8);
        this.worker = new Worker(new URL("./worker.ts", import.meta.url), { type: "module" });
        const t0 = performance.now();
        const out = new TransformStream<Uint8Array, Uint8Array>();
        const writer = out.writable.getWriter();
        void (async () => {
            for await (const msg of decodeMultiStream(out.readable, { extensionCodec: codec })) this.message(msg as unknown[]);
        })();
        this.ready = new Promise<void>((resolve, reject) => {
            let workerMarks: Record<string, number> = {};
            let cachedFiles = { wasm: false, runtime: false };
            this.worker.onmessage = (ev: MessageEvent<WorkerMessage>) => {
                const m = ev.data;
                if (m.type === "out") void writer.write(m.chunk);
                else if (m.type === "stderr") console.debug("nvim:", m.text);
                else if (m.type === "exit") {
                    this.error = m.error ?? `Neovim exited (${m.code})`;
                    reject(new Error(this.error));
                } else if (m.type === "boot") {
                    workerMarks = m.marks;
                    cachedFiles = m.cached;
                    void this.attach()
                        .then(() => {
                            const s = workerMarks.start ?? 0;
                            this.boot = {
                                runtime: (workerMarks.runtime ?? 0) - s,
                                fs: (workerMarks.fs ?? 0) - s,
                                compiled: (workerMarks.compiled ?? 0) - s,
                                ready: Math.round(performance.now() - t0),
                                cached: cachedFiles,
                            };
                            resolve();
                        })
                        .catch(reject);
                }
            };
            this.worker.onerror = (e) => {
                this.error = e.message;
                reject(new Error(e.message));
            };
        });
        void this.start(sab);
    }

    private async start(sab: SharedArrayBuffer) {
        let v = "";
        try {
            const m = (await (await fetch(`${BASE}manifest.json`, { cache: "no-cache" })).json()) as Record<string, string>;
            v = (m["nvim.wasm"] ?? "").slice(0, 16) + (m["nvim-runtime.tgz"] ?? "").slice(0, 16);
        } catch {
            // offline: whatever Cache Storage has under the unversioned names
        }
        const msg: StartMessage = {
            type: "start",
            input: sab,
            wasm: `${BASE}nvim.wasm?v=${v}`,
            runtime: `${BASE}nvim-runtime.tgz?v=${v}`,
            cache: "anneal-nvim",
            args: ["nvim", "--embed", "--clean", "-n", "-i", "NONE"],
            env: ["VIMRUNTIME=/nvim/runtime", "HOME=/home", "PWD=/drill", "XDG_CONFIG_HOME=/home/.config", "XDG_DATA_HOME=/home/.local/share", "XDG_STATE_HOME=/home/.local/state", "XDG_CACHE_HOME=/home/.cache", "TMPDIR=/tmp", "TERM=xterm-256color"],
        };
        this.worker.postMessage(msg);
        // old versions out of Cache Storage
        if (v) void caches?.open("anneal-nvim").then(async (c) => {
            for (const req of await c.keys()) if (!req.url.endsWith(v)) void c.delete(req);
        }).catch(() => undefined);
    }

    private async attach() {
        const [cols, rows] = this.size;
        await this.request("nvim_ui_attach", [cols, rows, { rgb: true, ext_linegrid: true }]);
        await this.request("nvim_exec_lua", [drillLua, []]);
    }

    private push(bytes: Uint8Array) {
        let tail = Atomics.load(this.ctrl, 1);
        for (let i = 0; i < bytes.length; i++) {
            this.data[tail] = bytes[i]!;
            tail = (tail + 1) % CAP;
        }
        Atomics.store(this.ctrl, 1, tail);
        Atomics.notify(this.ctrl, 1);
    }

    request<T = unknown>(method: string, params: unknown[] = []): Promise<T> {
        const id = this.next++;
        this.push(encode([0, id, method, params]));
        return new Promise<T>((ok, fail) => this.pending.set(id, { ok: ok as (v: unknown) => void, fail }));
    }

    notify(method: string, params: unknown[] = []) {
        this.push(encode([2, method, params]));
    }

    /** Runs Lua in Neovim and returns its result. */
    lua<T = unknown>(code: string, ...args: unknown[]): Promise<T> {
        return this.request<T>("nvim_exec_lua", [code, args]);
    }

    /** Types keys (Vim notation), as if at the keyboard. */
    input(keys: string) {
        this.keyAt ??= performance.now();
        this.notify("nvim_input", [keys]);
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

    /** Handles Neovim's `rpcnotify(chan, name, ...)` (one handler a name, the latest); returns the unsubscribe. */
    onNotify(name: string, fn: (args: unknown[]) => void): () => void {
        this.notes.set(name, fn);
        return () => {
            if (this.notes.get(name) === fn) this.notes.delete(name);
        };
    }

    private message(msg: unknown[]) {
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
            } else this.notes.get(msg[1] as string)?.(msg[2] as unknown[]);
        } else if (kind === 0) {
            // Neovim asking the page something (rpcrequest): nothing here answers; say so rather than hang
            this.push(encode([1, msg[1], "no handler", null]));
        }
    }
}

let host: NeovimHost | null = null;

/** Neovim can run here: the page is cross-origin isolated, so SharedArrayBuffer exists. */
export const neovimSupported = () => typeof SharedArrayBuffer !== "undefined" && globalThis.crossOriginIsolated === true;

/** The running Neovim, started on first use. Call it early (the Vim area does) so a drill opens without waiting. */
export function neovim(): NeovimHost {
    if (!host) {
        host = new NeovimHost();
        // its boot times and key latency, for measuring from a test or the console
        Object.defineProperty(globalThis, "__annealNeovim", { value: host, configurable: true });
    }
    return host;
}
