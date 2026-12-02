import { useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";

import { cn } from "@/shared/lib";

export interface SidePanelProps {
  /**
   * Which edge of the window the panel sits on; the handle is on the other
   * edge. A bottom panel is resized in height.
   */
  side: "left" | "right" | "bottom";
  /** Accessible name of the resize handle. */
  label: string;
  /** Width, or height for a bottom panel. */
  defaultWidth: number;
  minWidth: number;
  maxWidth: number;
  /** Remembers the size in this browser under this key. */
  storageKey?: string;
  className?: string;
  children: ReactNode;
}

/** Arrow-key step of the handle (Shift: ×4). */
const KEY_STEP = 8;

function clamp(v: number, min: number, max: number) {
  return Math.min(max, Math.max(min, v));
}

function stored(key: string | undefined): number | null {
  if (!key) return null;
  try {
    const v = Number(localStorage.getItem(key));
    return Number.isFinite(v) && v > 0 ? v : null;
  } catch {
    return null;
  }
}

function store(key: string | undefined, size: number) {
  if (!key) return;
  try {
    localStorage.setItem(key, String(Math.round(size)));
  } catch {
    // Storage blocked (private mode, policies): the size just isn't kept.
  }
}

/**
 * A side (or bottom) panel the user resizes by dragging its inner edge
 * (double-click resets). The size is remembered per browser when
 * `storageKey` is set.
 */
export function SidePanel({
  side,
  label,
  defaultWidth,
  minWidth,
  maxWidth,
  storageKey,
  className,
  children,
}: SidePanelProps) {
  const [size, setSize] = useState(() =>
    clamp(stored(storageKey) ?? defaultWidth, minWidth, maxWidth),
  );
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ at: number; size: number } | null>(null);
  const vertical = side === "bottom";
  // Dragging right widens a left panel and narrows a right one; dragging
  // up heightens a bottom panel.
  const sign = side === "left" ? 1 : -1;
  const coord = (e: PointerEvent) => (vertical ? e.clientY : e.clientX);

  const resize = (next: number, persist: boolean) => {
    const s = clamp(next, minWidth, maxWidth);
    setSize(s);
    if (persist) store(storageKey, s);
    return s;
  };

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { at: coord(e), size };
    setDragging(true);
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (d) resize(d.size + sign * (coord(e) - d.at), false);
  };
  const onPointerEnd = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    setDragging(false);
    resize(d.size + sign * (coord(e) - d.at), true);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = KEY_STEP * (e.shiftKey ? 4 : 1);
    const [plus, minus] = vertical ? ["ArrowDown", "ArrowUp"] : ["ArrowRight", "ArrowLeft"];
    const delta = e.key === plus ? step : e.key === minus ? -step : null;
    if (delta !== null) {
      e.preventDefault();
      resize(size + sign * delta, true);
    } else if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      resize(e.key === "Home" ? minWidth : maxWidth, true);
    }
  };

  return (
    <div
      className={cn(
        "relative flex shrink-0 flex-col",
        side === "left" ? "border-r" : side === "right" ? "border-l" : "border-t",
        className,
      )}
      style={vertical ? { height: size } : { width: size }}
    >
      {children}
      <div
        role="separator"
        aria-orientation={vertical ? "horizontal" : "vertical"}
        aria-label={label}
        aria-valuenow={Math.round(size)}
        aria-valuemin={minWidth}
        aria-valuemax={maxWidth}
        tabIndex={0}
        title="Drag to resize, double-click to reset"
        className={cn(
          // A 7 px hit area centered on the border, with a 2 px line shown
          // on hover, focus and drag.
          "group/handle absolute z-10 outline-none",
          vertical
            ? "inset-x-0 -top-1 h-[7px] cursor-row-resize"
            : "inset-y-0 w-[7px] cursor-col-resize",
          side === "left" && "-right-1",
          side === "right" && "-left-1",
        )}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={onPointerEnd}
        onPointerCancel={onPointerEnd}
        onDoubleClick={() => resize(defaultWidth, true)}
        onKeyDown={onKeyDown}
      >
        <div
          className={cn(
            "transition-colors delay-100",
            vertical ? "my-auto h-0.5 w-full translate-y-[2.5px]" : "mx-auto h-full w-0.5",
            "group-hover/handle:bg-selection group-focus-visible/handle:bg-selection",
            dragging && "bg-selection delay-0",
          )}
        />
      </div>
    </div>
  );
}
