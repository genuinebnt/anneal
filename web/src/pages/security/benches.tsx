// Where the interactive parts appear: in a lesson or on a challenge's page.
import type { ReactNode } from "react";
import { CompilerBench } from "../../security/bench/CompilerBench";
import { CpuBench } from "../../security/bench/CpuBench";
import { HexBench } from "../../security/bench/HexBench";

interface Bench {
    title: string;
    /** The text of the lesson it stands before. */
    before: string | "last h2";
    node: ReactNode;
}

const COPY = "Compile it two ways";
const LESSONS: Record<string, Bench> = {
    keygen: { title: "Run it yourself", before: "<p>Read it in three passes", node: <CpuBench /> },
    asm: { title: COPY, before: "last h2", node: <CompilerBench setup={{ id: "l-asm", program: "make", pair: "opt", size: [6, 762], title: COPY, lead: "The same C through two builds. Choose a line to see what it became in each." }} /> },
    defences: { title: "See the canary appear", before: "last h2", node: <CompilerBench setup={{ id: "l-defences", program: "greet", pair: "can", size: [9, 594], title: "See the canary appear", lead: "The same copy loop, built without and with the secret check. Choose a line to follow it." }} /> },
};
/** `end`: the way on once the exercise in the bench is done. `onDone`: it was done. */
const STEPS: Record<string, (end: ReactNode, onDone: () => void) => ReactNode> = {
    "t-hex": (_, onDone) => <HexBench onOpen={onDone} />,
    threechips: () => <CompilerBench setup={{ id: "c-threechips", program: "check", pair: "three", size: [13, 844], title: "One function, three processors", lead: "This is `check` from `lock.c`. Find the same loop on each processor." }} />,
    hello: (end) => <CompilerBench end={end} setup={{ id: "c-hello", program: "check", pair: "opt", size: [13, 1204], title: "Match the lines", lead: "This is `check` from `lock.c`. Pick a line of C, then press an instruction it became.", covered: true }} />,
};

/** Lessons with something to run in them. */
export const INTERACTIVE = new Set(Object.keys(LESSONS));
export const lessonBench = (id: string): Bench | undefined => LESSONS[id];
export const stepBench = (id: string, end: ReactNode, onDone: () => void): ReactNode => STEPS[id]?.(end, onDone) ?? null;
