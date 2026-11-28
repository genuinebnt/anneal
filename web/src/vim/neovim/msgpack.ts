// Reads the msgpack-RPC stream Neovim writes, synchronously and chunk by chunk, so each message is known to have come
// out of a given chunk of stdout (the drill relies on that to know which keys a report covers). A message cut across
// chunks waits for the rest. Neovim's Buffer, Window and Tabpage handles (extensions 0-2) read as their number.

class Incomplete extends Error {}
const INCOMPLETE = new Incomplete();
const utf8 = new TextDecoder();

export class StreamDecoder {
    private buf: Uint8Array = new Uint8Array(0);
    private view = new DataView(this.buf.buffer);
    private pos = 0;

    /** Adds a chunk and calls `each` for every message it completes. */
    push(chunk: Uint8Array, each: (msg: unknown) => void) {
        if (this.pos < this.buf.length) {
            const joined = new Uint8Array(this.buf.length - this.pos + chunk.length);
            joined.set(this.buf.subarray(this.pos));
            joined.set(chunk, this.buf.length - this.pos);
            this.buf = joined;
        } else {
            this.buf = chunk;
        }
        this.view = new DataView(this.buf.buffer, this.buf.byteOffset, this.buf.byteLength);
        this.pos = 0;
        for (;;) {
            if (this.pos >= this.buf.length) return;
            const start = this.pos;
            let msg: unknown;
            try {
                msg = this.value();
            } catch (e) {
                if (e !== INCOMPLETE) throw e;
                this.pos = start;
                return;
            }
            each(msg);
        }
    }

    private need(n: number) {
        if (this.pos + n > this.buf.length) throw INCOMPLETE;
    }

    private u8() {
        this.need(1);
        return this.buf[this.pos++]!;
    }

    private num(kind: "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" | "f32" | "f64"): number {
        const size = { u16: 2, u32: 4, u64: 8, i8: 1, i16: 2, i32: 4, i64: 8, f32: 4, f64: 8 }[kind];
        this.need(size);
        const v = this.view;
        const p = this.pos;
        this.pos += size;
        switch (kind) {
            case "u16": return v.getUint16(p);
            case "u32": return v.getUint32(p);
            case "u64": return Number(v.getBigUint64(p));
            case "i8": return v.getInt8(p);
            case "i16": return v.getInt16(p);
            case "i32": return v.getInt32(p);
            case "i64": return Number(v.getBigInt64(p));
            case "f32": return v.getFloat32(p);
            case "f64": return v.getFloat64(p);
        }
    }

    private bytes(n: number): Uint8Array {
        this.need(n);
        const b = this.buf.subarray(this.pos, this.pos + n);
        this.pos += n;
        return b;
    }

    private str(n: number) {
        return utf8.decode(this.bytes(n));
    }

    private array(n: number) {
        const out: unknown[] = new Array(n);
        for (let i = 0; i < n; i++) out[i] = this.value();
        return out;
    }

    private map(n: number) {
        const out: Record<string, unknown> = {};
        for (let i = 0; i < n; i++) {
            const k = this.value();
            out[String(k)] = this.value();
        }
        return out;
    }

    private ext(n: number) {
        this.u8(); // the type: Buffer, Window or Tabpage, all an integer inside
        const inner = new StreamDecoder();
        let v: unknown = null;
        inner.push(this.bytes(n).slice(), (m) => (v = m));
        return v;
    }

    private value(): unknown {
        const t = this.u8();
        if (t <= 0x7f) return t;
        if (t >= 0xe0) return t - 0x100;
        if (t >= 0xa0 && t <= 0xbf) return this.str(t & 0x1f);
        if (t >= 0x90 && t <= 0x9f) return this.array(t & 0x0f);
        if (t >= 0x80 && t <= 0x8f) return this.map(t & 0x0f);
        switch (t) {
            case 0xc0: return null;
            case 0xc2: return false;
            case 0xc3: return true;
            case 0xc4: return this.bytes(this.u8()).slice();
            case 0xc5: return this.bytes(this.num("u16")).slice();
            case 0xc6: return this.bytes(this.num("u32")).slice();
            case 0xc7: return this.ext(this.u8());
            case 0xc8: return this.ext(this.num("u16"));
            case 0xc9: return this.ext(this.num("u32"));
            case 0xca: return this.num("f32");
            case 0xcb: return this.num("f64");
            case 0xcc: return this.u8();
            case 0xcd: return this.num("u16");
            case 0xce: return this.num("u32");
            case 0xcf: return this.num("u64");
            case 0xd0: return this.num("i8");
            case 0xd1: return this.num("i16");
            case 0xd2: return this.num("i32");
            case 0xd3: return this.num("i64");
            case 0xd4: return this.ext(1);
            case 0xd5: return this.ext(2);
            case 0xd6: return this.ext(4);
            case 0xd7: return this.ext(8);
            case 0xd8: return this.ext(16);
            case 0xd9: return this.str(this.u8());
            case 0xda: return this.str(this.num("u16"));
            case 0xdb: return this.str(this.num("u32"));
            case 0xdc: return this.array(this.num("u16"));
            case 0xdd: return this.array(this.num("u32"));
            case 0xde: return this.map(this.num("u16"));
            case 0xdf: return this.map(this.num("u32"));
        }
        throw new Error(`msgpack: unknown type 0x${t.toString(16)}`);
    }
}
