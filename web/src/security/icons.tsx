// The Security section's icons, drawn on one 16-pixel grid.
const draw = (d: string, width = 1.8, cls?: string) =>
    function Icon() {
        return (
            <svg className={cls} viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth={width} strokeLinecap="round" strokeLinejoin="round" aria-hidden="true">
                <path d={d} />
            </svg>
        );
    };

export const Book = draw("M8 4.3C6.7 3.3 5 2.9 2.3 2.9v9.4c2.7 0 4.4.4 5.7 1.4 1.3-1 3-1.4 5.7-1.4V2.9c-2.7 0-4.4.4-5.7 1.4zM8 4.3v9.4", 1.4, "hx-bk");
export const Chevron = draw("M3.5 6 8 10.5 12.5 6", 1.8, "hx-chev");
export const Out = draw("M6 3.5H3.5v9h9V10M9 3h4v4M13 3 7.5 8.5", 1.6);
export const TickMark = draw("M3.5 8.5l3 3 6-7", 2.4);
export const Left = draw("M10 3.5 5.5 8l4.5 4.5");
export const Right = draw("M6 3.5 10.5 8 6 12.5");
export const Down = draw("M8 3v9.5M3.8 8.4 8 12.6l4.2-4.2", 1.6);
export const Close = draw("M4 4l8 8M12 4l-8 8");
export const Pen = draw("M3 13l.7-3 7-7 2.3 2.3-7 7zM9.2 4.5l2.3 2.3", 1.4, "hx-pen");
export const Small = draw("M5 5l6 6M11 5l-6 6");
