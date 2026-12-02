import { Pause, Play, SkipBack, SkipForward, StepBack, StepForward } from "lucide-react";
import { useEffect, useRef, type ReactNode } from "react";

import { frameOf, useAnimate } from "@/entities/animation";
import { useEngine } from "@/shared/engine";
import { Button, Tooltip, TooltipContent, TooltipTrigger } from "@/shared/ui";

function Control({
  label,
  onClick,
  disabled,
  children,
}: {
  label: string;
  onClick: () => void;
  disabled?: boolean;
  children: ReactNode;
}) {
  return (
    <Tooltip>
      <TooltipTrigger asChild>
        <Button
          variant="ghost"
          size="icon"
          className="size-7"
          aria-label={label}
          disabled={disabled}
          onClick={onClick}
        >
          {children}
        </Button>
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}

/**
 * The playhead's frame. Played frames update it through a ref, not React
 * state (design doc §3); typing a frame moves the playhead there.
 */
function FrameField({ fps, disabled }: { fps: number; disabled: boolean }) {
  const engine = useEngine();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const show = () => {
      const el = input.current;
      if (el && document.activeElement !== el) {
        el.value = String(frameOf(engine.app.time(), fps));
      }
    };
    show();
    return engine.onFrame(show);
  }, [engine, fps]);

  const commit = (el: HTMLInputElement) => {
    const frame = Number.parseFloat(el.value);
    if (Number.isFinite(frame)) engine.run((app) => app.set_time(frame / fps));
    el.value = String(frameOf(engine.app.time(), fps));
  };
  return (
    <label className="flex h-7 items-center gap-1 rounded-md bg-input/30 px-1.5" title="Frame">
      <span className="text-muted-foreground">F</span>
      <input
        ref={input}
        aria-label="Frame"
        data-testid="frame"
        disabled={disabled}
        className="w-10 bg-transparent tabular-nums outline-none"
        onFocus={(e) => e.currentTarget.select()}
        onBlur={(e) => commit(e.currentTarget)}
        onKeyDown={(e) => {
          if (e.key === "Enter") e.currentTarget.blur();
          if (e.key === "Escape") {
            e.currentTarget.value = String(frameOf(engine.app.time(), fps));
            e.currentTarget.blur();
          }
        }}
      />
    </label>
  );
}

/** Play/pause, frame steps, start and end, and the playhead's frame. */
export function PlaybackControls() {
  const engine = useEngine();
  const animate = useAnimate();
  const none = animate.animation === null;
  return (
    <div className="flex items-center gap-0.5">
      <Control label="Go to start (Home)" disabled={none} onClick={() => engine.run((a) => a.go_to_start())}>
        <SkipBack />
      </Control>
      <Control label="Previous frame (,)" disabled={none} onClick={() => engine.run((a) => a.step(-1))}>
        <StepBack />
      </Control>
      <Control
        label={animate.playing ? "Pause (Shift+Space)" : "Play (Shift+Space)"}
        disabled={none}
        onClick={() => engine.run((a) => a.toggle_play())}
      >
        {animate.playing ? <Pause /> : <Play />}
      </Control>
      <Control label="Next frame (.)" disabled={none} onClick={() => engine.run((a) => a.step(1))}>
        <StepForward />
      </Control>
      <Control label="Go to end (End)" disabled={none} onClick={() => engine.run((a) => a.go_to_end())}>
        <SkipForward />
      </Control>
      <FrameField fps={animate.fps} disabled={none} />
    </div>
  );
}
