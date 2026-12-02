import { cn } from "@/shared/lib";

export interface KeyToggleProps {
  /**
   * `"key"`: a key at the playhead (filled); `"track"`: animated, no key
   * here (outlined); `"none"`: not animated (faint).
   */
  state: "key" | "track" | "none";
  /** What the property is, for the accessible name. */
  label: string;
  onToggle: () => void;
  className?: string;
}

/** A keyframe diamond: adds a key at the playhead, or removes the one there. */
export function KeyToggle({ state, label, onToggle, className }: KeyToggleProps) {
  return (
    <button
      type="button"
      aria-label={state === "key" ? `Remove ${label} key` : `Add ${label} key`}
      aria-pressed={state === "key"}
      data-key-state={state}
      title={state === "key" ? "Remove key" : "Add key"}
      className={cn(
        "grid size-4 shrink-0 place-items-center rounded-sm outline-none focus-visible:ring-1 focus-visible:ring-ring",
        className,
      )}
      onPointerDown={(e) => e.stopPropagation()}
      onClick={(e) => {
        e.preventDefault();
        onToggle();
      }}
    >
      <span
        className={cn(
          "block size-[7px] rotate-45 border",
          state === "key" && "border-selection bg-selection",
          state === "track" && "border-selection",
          state === "none" && "border-muted-foreground/50 hover:border-muted-foreground",
        )}
      />
    </button>
  );
}
