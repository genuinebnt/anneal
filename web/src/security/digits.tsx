import { useEffect, useRef } from "react";
import { calm } from "./morph";

/** The two digits of a byte. When `lit` changes they run through a few values and settle, which is how a byte shows that it changed.
 *  `from`: what it was before it appeared. */
export function Digits({ code, lit, from = lit }: { code: string; lit: boolean; from?: boolean }) {
    const el = useRef<HTMLSpanElement>(null);
    const was = useRef(from);
    useEffect(() => {
        if (was.current === lit) return;
        was.current = lit;
        const e = el.current;
        if (!e || calm()) return;
        const digit = () => "0123456789ABCDEF"[(Math.random() * 16) | 0]!;
        let n = 0;
        const t = setInterval(() => {
            if (++n > 7) clearInterval(t);
            e.textContent = n > 7 ? code : digit() + digit();
        }, 40);
        return () => {
            clearInterval(t);
            e.textContent = code;
        };
    }, [lit, code]);
    return <span ref={el}>{code}</span>;
}
