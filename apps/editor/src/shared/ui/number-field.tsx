import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";

import { cn } from "@/shared/lib";

/** Pointer travel (CSS px) before a press on the label starts scrubbing. */
const SCRUB_THRESHOLD = 2;

export interface NumberFieldProps {
  /** Short label; dragging it left or right scrubs the value. */
  label: string;
  /** Accessible name when the label is an abbreviation. */
  title?: string;
  value: number;
  /** Change per pixel of scrubbing, in shown units (Shift: ×10). */
  step?: number;
  min?: number;
  max?: number;
  /** Decimals shown. */
  precision?: number;
  /** Shown values are `value × scale` (for example 100 for percent). */
  scale?: number;
  suffix?: string;
  disabled?: boolean;
  /** Why the field is disabled (a tooltip). */
  disabledReason?: string;
  /** Shown after the value (a keyframe toggle). */
  adornment?: ReactNode;
  className?: string;
  /** A typed value (Enter, blur, arrow keys). */
  onCommit: (value: number) => void;
  /** Scrubbing: start, each new value, then end (commit, or cancel on Esc). */
  onScrubStart?: () => void;
  onScrub?: (value: number) => void;
  onScrubEnd?: (commit: boolean) => void;
}

function clamp(v: number, min = -Infinity, max = Infinity) {
  return Math.min(max, Math.max(min, v));
}

function format(v: number, precision: number) {
  return String(Number(v.toFixed(precision)));
}

/** A number input whose label scrubs the value. */
export function NumberField({
  label,
  title,
  value,
  step = 1,
  min,
  max,
  precision = 2,
  scale = 1,
  suffix,
  disabled,
  disabledReason,
  adornment,
  className,
  onCommit,
  onScrubStart,
  onScrub,
  onScrubEnd,
}: NumberFieldProps) {
  const shown = format(value * scale, precision);
  const [text, setText] = useState(shown);
  const [editing, setEditing] = useState(false);
  const scrub = useRef<{ x: number; start: number; active: boolean } | null>(null);
  const endRef = useRef(onScrubEnd);
  endRef.current = onScrubEnd;

  useEffect(() => {
    if (!editing) setText(shown);
  }, [shown, editing]);

  const commitText = () => {
    setEditing(false);
    const parsed = Number.parseFloat(text);
    if (!Number.isFinite(parsed)) {
      setText(shown);
      return;
    }
    const next = clamp(parsed / scale, min, max);
    if (format(next * scale, precision) !== shown) onCommit(next);
  };

  const onKeyDown = (e: KeyboardEvent<HTMLInputElement>) => {
    const input = e.currentTarget;
    if (e.key === "Enter") {
      input.blur();
    } else if (e.key === "Escape") {
      setText(shown);
      setEditing(false);
      requestAnimationFrame(() => input.blur());
    } else if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const delta = (e.key === "ArrowUp" ? step : -step) * (e.shiftKey ? 10 : 1);
      const next = clamp(value + delta / scale, min, max);
      onCommit(next);
      setText(format(next * scale, precision));
    }
  };

  // Esc during a scrub cancels it.
  useEffect(() => {
    const onKey = (e: globalThis.KeyboardEvent) => {
      if (e.key === "Escape" && scrub.current?.active) {
        e.stopPropagation();
        scrub.current = null;
        endRef.current?.(false);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  const endScrub = (commit: boolean) => {
    const s = scrub.current;
    scrub.current = null;
    if (s?.active) onScrubEnd?.(commit);
  };

  const onLabelDown = (e: PointerEvent<HTMLSpanElement>) => {
    if (disabled || e.button !== 0) return;
    e.preventDefault();
    e.currentTarget.setPointerCapture(e.pointerId);
    scrub.current = { x: e.clientX, start: value, active: false };
  };

  const onLabelMove = (e: PointerEvent<HTMLSpanElement>) => {
    const s = scrub.current;
    if (!s) return;
    const dx = e.clientX - s.x;
    if (!s.active) {
      if (Math.abs(dx) < SCRUB_THRESHOLD) return;
      s.active = true;
      onScrubStart?.();
    }
    const perPixel = (step * (e.shiftKey ? 10 : 1)) / scale;
    const unit = 10 ** -precision / scale;
    const raw = s.start + dx * perPixel;
    onScrub?.(clamp(Math.round(raw / unit) * unit, min, max));
  };

  return (
    <label
      title={disabled && disabledReason ? disabledReason : title}
      className={cn(
        "flex h-7 min-w-0 items-center gap-1 rounded-md border border-transparent bg-input/30 px-1.5",
        "focus-within:border-ring hover:border-input",
        disabled && "opacity-50 *:pointer-events-none",
        className,
      )}
    >
      <span
        className="min-w-3 shrink-0 cursor-ew-resize text-center text-muted-foreground"
        onPointerDown={onLabelDown}
        onPointerMove={onLabelMove}
        onPointerUp={() => endScrub(true)}
        onPointerCancel={() => endScrub(false)}
      >
        {label}
      </span>
      <input
        className="w-full min-w-0 bg-transparent tabular-nums outline-none"
        value={text}
        disabled={disabled}
        aria-label={title ?? label}
        onFocus={(e) => {
          setEditing(true);
          e.currentTarget.select();
        }}
        onChange={(e) => setText(e.currentTarget.value)}
        onBlur={commitText}
        onKeyDown={onKeyDown}
      />
      {suffix && <span className="shrink-0 text-muted-foreground">{suffix}</span>}
      {adornment}
    </label>
  );
}
