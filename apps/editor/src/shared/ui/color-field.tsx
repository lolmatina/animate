import { useEffect, useRef, useState } from "react";

import { cn } from "@/shared/lib";

export interface ColorFieldProps {
  /** `#RRGGBB` or `#RRGGBBAA`. */
  value: string;
  className?: string;
  /** Live changes from the native picker (one gesture): start, values, end. */
  onPickStart?: () => void;
  onPick?: (hex: string) => void;
  onPickEnd?: () => void;
  /** A typed hex value. */
  onCommit: (hex: string) => void;
}

/** Splits `#RRGGBB[AA]` into the RGB part and the alpha byte. */
function split(hex: string): [string, string] {
  const h = hex.toUpperCase();
  return [h.slice(0, 7), h.length === 9 ? h.slice(7) : "FF"];
}

function join(rgb: string, alpha: string) {
  return (alpha === "FF" ? rgb : `${rgb}${alpha}`).toUpperCase();
}

const HEX = /^#?([0-9a-f]{6}|[0-9a-f]{8})$/i;

/** A color swatch (the native picker) and a hex input. The picker keeps alpha. */
export function ColorField({
  value,
  className,
  onPickStart,
  onPick,
  onPickEnd,
  onCommit,
}: ColorFieldProps) {
  const [rgb, alpha] = split(value);
  const [text, setText] = useState(value.toUpperCase());
  const [editing, setEditing] = useState(false);
  const picker = useRef<HTMLInputElement>(null);
  const picking = useRef(false);
  const endRef = useRef(onPickEnd);
  endRef.current = onPickEnd;

  useEffect(() => {
    if (!editing) setText(value.toUpperCase());
  }, [value, editing]);

  // The native `change` event ends a pick (React's onChange is `input`).
  useEffect(() => {
    const el = picker.current;
    if (!el) return;
    const onChange = () => {
      if (picking.current) {
        picking.current = false;
        endRef.current?.();
      }
    };
    el.addEventListener("change", onChange);
    return () => el.removeEventListener("change", onChange);
  }, []);

  const commitText = () => {
    setEditing(false);
    const digits = HEX.exec(text.trim())?.[1];
    if (!digits) {
      setText(value.toUpperCase());
      return;
    }
    const hex = join(`#${digits.slice(0, 6)}`, digits.length === 8 ? digits.slice(6) : "FF");
    if (hex !== value.toUpperCase()) onCommit(hex);
  };

  return (
    <div
      className={cn(
        "flex h-7 min-w-0 items-center gap-1.5 rounded-md border border-transparent bg-input/30 px-1",
        "focus-within:border-ring hover:border-input",
        className,
      )}
    >
      <input
        ref={picker}
        type="color"
        aria-label="Pick color"
        className="size-5 shrink-0 cursor-pointer rounded border-0 bg-transparent p-0"
        value={rgb.toLowerCase()}
        onChange={(e) => {
          if (!picking.current) {
            picking.current = true;
            onPickStart?.();
          }
          onPick?.(join(e.currentTarget.value, alpha));
        }}
      />
      <input
        className="w-full min-w-0 bg-transparent font-mono uppercase outline-none"
        aria-label="Hex color"
        value={text}
        onFocus={(e) => {
          setEditing(true);
          e.currentTarget.select();
        }}
        onChange={(e) => setText(e.currentTarget.value)}
        onBlur={commitText}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            setText(value.toUpperCase());
            setEditing(false);
          }
        }}
      />
    </div>
  );
}
