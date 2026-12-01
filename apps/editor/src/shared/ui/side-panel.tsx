import { useRef, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from "react";

import { cn } from "@/shared/lib";

export interface SidePanelProps {
  /** Which edge of the window the panel sits on; the handle is on the other edge. */
  side: "left" | "right";
  /** Accessible name of the resize handle. */
  label: string;
  defaultWidth: number;
  minWidth: number;
  maxWidth: number;
  /** Remembers the width in this browser under this key. */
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

function store(key: string | undefined, width: number) {
  if (!key) return;
  try {
    localStorage.setItem(key, String(Math.round(width)));
  } catch {
    // Storage blocked (private mode, policies): the width just isn't kept.
  }
}

/**
 * A side panel the user resizes by dragging its inner edge (double-click
 * resets). The width is remembered per browser when `storageKey` is set.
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
  const [width, setWidth] = useState(() =>
    clamp(stored(storageKey) ?? defaultWidth, minWidth, maxWidth),
  );
  const [dragging, setDragging] = useState(false);
  const drag = useRef<{ x: number; width: number } | null>(null);
  // Dragging right widens a left panel and narrows a right one.
  const sign = side === "left" ? 1 : -1;

  const resize = (next: number, persist: boolean) => {
    const w = clamp(next, minWidth, maxWidth);
    setWidth(w);
    if (persist) store(storageKey, w);
    return w;
  };

  const onPointerDown = (e: PointerEvent<HTMLDivElement>) => {
    if (e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    drag.current = { x: e.clientX, width };
    setDragging(true);
  };
  const onPointerMove = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (d) resize(d.width + sign * (e.clientX - d.x), false);
  };
  const onPointerEnd = (e: PointerEvent<HTMLDivElement>) => {
    const d = drag.current;
    if (!d) return;
    drag.current = null;
    setDragging(false);
    resize(d.width + sign * (e.clientX - d.x), true);
  };
  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    const step = KEY_STEP * (e.shiftKey ? 4 : 1);
    const delta =
      e.key === "ArrowRight" ? step : e.key === "ArrowLeft" ? -step : null;
    if (delta !== null) {
      e.preventDefault();
      resize(width + sign * delta, true);
    } else if (e.key === "Home" || e.key === "End") {
      e.preventDefault();
      resize(e.key === "Home" ? minWidth : maxWidth, true);
    }
  };

  return (
    <div
      className={cn(
        "relative flex shrink-0 flex-col",
        side === "left" ? "border-r" : "border-l",
        className,
      )}
      style={{ width }}
    >
      {children}
      <div
        role="separator"
        aria-orientation="vertical"
        aria-label={label}
        aria-valuenow={Math.round(width)}
        aria-valuemin={minWidth}
        aria-valuemax={maxWidth}
        tabIndex={0}
        title="Drag to resize, double-click to reset"
        className={cn(
          // A 7 px hit area centered on the border, with a 2 px line shown
          // on hover, focus and drag.
          "group/handle absolute inset-y-0 z-10 w-[7px] cursor-col-resize outline-none",
          side === "left" ? "-right-1" : "-left-1",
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
            "mx-auto h-full w-0.5 transition-colors delay-100",
            "group-hover/handle:bg-selection group-focus-visible/handle:bg-selection",
            dragging && "bg-selection delay-0",
          )}
        />
      </div>
    </div>
  );
}
