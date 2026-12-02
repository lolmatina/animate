import { useRef, useState, type PointerEvent } from "react";

import type { Ease } from "@/shared/engine";

/** Preview size and inner padding (CSS px). */
const W = 160;
const H = 120;
const PAD = 12;

export type Cubic = [number, number, number, number];

/** The vertical range shown: at least −0.25…1.25, grown for overshoots. */
function rangeOf(c: Cubic | null): [number, number] {
  const ys = c ? [c[1], c[3]] : [];
  return [Math.min(-0.25, ...ys) - 0.05, Math.max(1.25, ...ys) + 0.05];
}

export interface CurvePreviewProps {
  /** `null` when the selected keys have different eases. */
  ease: Ease | null;
  /** Handle drags: start, each new cubic, then end (commit or cancel). */
  onDragStart: () => void;
  onDrag: (cubic: Cubic) => void;
  onDragEnd: (commit: boolean) => void;
}

/**
 * The normalized ease (0–1 in time and value) with its two handles. Linear
 * shows its handles at the thirds: dragging one makes it a cubic. Hold has
 * no handles.
 */
export function CurvePreview({ ease, onDragStart, onDrag, onDragEnd }: CurvePreviewProps) {
  const cubic: Cubic | null =
    ease === null || ease === "hold" ? null : ease === "linear" ? [1 / 3, 1 / 3, 2 / 3, 2 / 3] : ease;
  // The range stays put during a drag, so the handle doesn't run away.
  const [frozen, setFrozen] = useState<[number, number] | null>(null);
  const [lo, hi] = frozen ?? rangeOf(cubic);
  const drag = useRef<{ side: 0 | 1; start: Cubic; moved: boolean } | null>(null);

  const sx = (x: number) => PAD + x * (W - 2 * PAD);
  const sy = (y: number) => H - PAD - ((y - lo) / (hi - lo)) * (H - 2 * PAD);
  const toEase = (e: PointerEvent<SVGSVGElement>): [number, number] => {
    const r = e.currentTarget.getBoundingClientRect();
    const px = ((e.clientX - r.left) / r.width) * W;
    const py = ((e.clientY - r.top) / r.height) * H;
    const x = Math.min(1, Math.max(0, (px - PAD) / (W - 2 * PAD)));
    const y = lo + ((H - PAD - py) / (H - 2 * PAD)) * (hi - lo);
    return [Math.round(x * 1000) / 1000, Math.round(y * 1000) / 1000];
  };

  const onDown = (side: 0 | 1) => (e: PointerEvent<SVGCircleElement>) => {
    if (!cubic || e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    e.currentTarget.ownerSVGElement?.setPointerCapture(e.pointerId);
    drag.current = { side, start: cubic, moved: false };
    setFrozen([lo, hi]);
  };
  const onMove = (e: PointerEvent<SVGSVGElement>) => {
    const d = drag.current;
    if (!d) return;
    if (!d.moved) {
      d.moved = true;
      onDragStart();
    }
    const [x, y] = toEase(e);
    const next: Cubic = [...d.start];
    if (d.side === 0) [next[0], next[1]] = [x, y];
    else [next[2], next[3]] = [x, y];
    onDrag(next);
  };
  const onUp = (commit: boolean) => () => {
    const d = drag.current;
    drag.current = null;
    setFrozen(null);
    if (d?.moved) onDragEnd(commit);
  };

  const p0 = [sx(0), sy(0)] as const;
  const p3 = [sx(1), sy(1)] as const;
  const h1 = cubic ? ([sx(cubic[0]), sy(cubic[1])] as const) : null;
  const h2 = cubic ? ([sx(cubic[2]), sy(cubic[3])] as const) : null;
  let path: string | null = null;
  if (ease === "hold") path = `M${p0[0]},${p0[1]} H${p3[0]} V${p3[1]}`;
  else if (h1 && h2) path = `M${p0[0]},${p0[1]} C${h1[0]},${h1[1]} ${h2[0]},${h2[1]} ${p3[0]},${p3[1]}`;

  return (
    <svg
      viewBox={`0 0 ${W} ${H}`}
      width={W}
      height={H}
      className="block touch-none rounded-md border bg-background"
      data-testid="curve-preview"
      onPointerMove={onMove}
      onPointerUp={onUp(true)}
      onPointerCancel={onUp(false)}
    >
      {/* The 0–1 box. */}
      <rect
        x={p0[0]}
        y={p3[1]}
        width={p3[0] - p0[0]}
        height={p0[1] - p3[1]}
        className="fill-foreground/5 stroke-border"
      />
      {path && <path d={path} className="fill-none stroke-foreground" strokeWidth={1.5} />}
      {h1 && h2 && (
        <>
          <line x1={p0[0]} y1={p0[1]} x2={h1[0]} y2={h1[1]} className="stroke-selection" />
          <line x1={p3[0]} y1={p3[1]} x2={h2[0]} y2={h2[1]} className="stroke-selection" />
          {[h1, h2].map((h, i) => (
            <circle
              key={i}
              cx={h[0]}
              cy={h[1]}
              r={4.5}
              data-testid={`curve-handle-${i + 1}`}
              className="cursor-grab fill-background stroke-selection"
              strokeWidth={1.5}
              onPointerDown={onDown(i as 0 | 1)}
            />
          ))}
        </>
      )}
      {ease === null && (
        <text x={W / 2} y={H / 2} textAnchor="middle" dominantBaseline="middle" className="fill-muted-foreground text-[11px]">
          Mixed
        </text>
      )}
    </svg>
  );
}
