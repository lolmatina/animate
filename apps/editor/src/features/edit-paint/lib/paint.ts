import type { NodeInfo, Paint } from "@/shared/engine";

export type PaintType = Paint["type"];
export type PaintList = "fills" | "strokes";

/** The node's half size, to place new gradients across the shape. */
function halfSize(node: NodeInfo): [number, number] {
  return [(node.w ?? 100) / 2, (node.h ?? 100) / 2];
}

/** The paint's main color: its color, or its first stop's. */
export function mainColor(p: Paint): string {
  return p.color ?? p.stops?.[0]?.color ?? "#000000";
}

/** Stroke settings carried over when the paint type changes. */
function strokeSettings(p: Paint): Partial<Paint> {
  const { width, cap, join, miterLimit } = p;
  return Object.fromEntries(
    Object.entries({ width, cap, join, miterLimit }).filter(([, v]) => v !== undefined),
  );
}

/** `p` converted to `type`, keeping its colors where it can. */
export function withType(p: Paint, type: PaintType, node: NodeInfo): Paint {
  if (p.type === type) return p;
  const color = mainColor(p);
  const stops = p.stops ?? [
    { offset: 0, color },
    { offset: 1, color: `${color.slice(0, 7)}00` },
  ];
  const [hw, hh] = halfSize(node);
  const base = strokeSettings(p);
  switch (type) {
    case "solid":
      return { ...base, type, color };
    case "linear":
      return { ...base, type, start: [-hw, 0], end: [hw, 0], stops };
    case "radial":
      return { ...base, type, center: [0, 0], radius: Math.max(hw, hh), stops };
  }
}

export function newPaint(list: PaintList): Paint {
  return list === "fills"
    ? { type: "solid", color: "#D4D4D8" }
    : { type: "solid", color: "#18181B", width: 1, cap: "butt", join: "miter", miterLimit: 4 };
}

/** The list with paint `i` replaced. */
export function replaced(paints: Paint[], i: number, p: Paint): Paint[] {
  return paints.map((q, j) => (j === i ? p : q));
}

/** A stop added halfway into the widest gap, with the color there. */
export function withStopAdded(p: Paint): Paint {
  const stops = [...(p.stops ?? [])];
  if (stops.length === 0) return { ...p, stops: [{ offset: 0, color: "#000000" }] };
  let at = stops.length;
  let offset = 1;
  let widest = -1;
  for (let i = 0; i <= stops.length; i++) {
    const a = i === 0 ? 0 : stops[i - 1]!.offset;
    const b = i === stops.length ? 1 : stops[i]!.offset;
    if (b - a > widest) {
      widest = b - a;
      at = i;
      offset = (a + b) / 2;
    }
  }
  const color = stops[Math.min(at, stops.length - 1)]!.color;
  stops.splice(at, 0, { offset, color });
  return { ...p, stops };
}

/**
 * Stop `i` moved to `offset`, kept between its neighbors (the format needs
 * increasing offsets).
 */
export function withStopOffset(p: Paint, i: number, offset: number): Paint {
  const stops = [...(p.stops ?? [])];
  const lo = stops[i - 1]?.offset ?? 0;
  const hi = stops[i + 1]?.offset ?? 1;
  stops[i] = { ...stops[i]!, offset: Math.min(hi, Math.max(lo, offset)) };
  return { ...p, stops };
}
