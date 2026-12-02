import { ChevronDown } from "lucide-react";
import { useRef } from "react";

import {
  cubicOf,
  easePresets,
  setSelectedEase,
  useKeyEase,
  usePresetMenu,
} from "@/entities/animation";
import { useEngine, type Ease, type EasePreset, type Engine } from "@/shared/engine";
import {
  Button,
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuContent,
  DropdownMenuSeparator,
  DropdownMenuSub,
  DropdownMenuSubContent,
  DropdownMenuSubTrigger,
  DropdownMenuTrigger,
  NumberField,
  PanelSection,
  ToggleGroup,
  ToggleGroupItem,
} from "@/shared/ui";

import { CurvePreview, type Cubic } from "./curve-preview";

type Kind = "hold" | "linear" | "cubic";

function kindOf(ease: Ease | null): Kind | null {
  if (ease === null) return null;
  return ease === "hold" || ease === "linear" ? ease : "cubic";
}

function selectedKeys(engine: Engine): string[] {
  return JSON.parse(engine.app.selected_keys()) as string[];
}

/** A gesture setting the ease of the selected keys: one undo step. */
function useEaseGesture(label: string) {
  const engine = useEngine();
  const keys = useRef<string[]>([]);
  return {
    start: () => {
      keys.current = selectedKeys(engine);
      engine.beginGesture(label);
    },
    update: (ease: Ease) => {
      if (keys.current.length > 0) {
        engine.updateGesture([{ type: "setEase", keys: keys.current, ease }]);
      }
    },
    end: (commit: boolean) => engine.endGesture(commit),
  };
}

function PresetPicker({ current, label }: { current: string | null; label: string }) {
  const engine = useEngine();
  const menu = usePresetMenu();
  const item = (p: EasePreset, text = p.label) => (
    <DropdownMenuCheckboxItem
      key={p.name}
      checked={current === p.name}
      onSelect={() => setSelectedEase(engine, p.ease)}
    >
      {text}
    </DropdownMenuCheckboxItem>
  );
  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="outline"
          size="sm"
          className="h-7 w-full justify-between px-2 text-xs font-normal"
          data-testid="ease-preset"
        >
          {label}
          <ChevronDown className="size-3.5 text-muted-foreground" />
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="start" className="w-48">
        {menu.groups.map((group, i) => (
          <div key={i} role="group">
            {i > 0 && <DropdownMenuSeparator />}
            {group.map((p) => item(p))}
          </div>
        ))}
        <DropdownMenuSeparator />
        {menu.families.map(({ family, presets }) => (
          <DropdownMenuSub key={family}>
            <DropdownMenuSubTrigger className="pl-8">{family}</DropdownMenuSubTrigger>
            <DropdownMenuSubContent className="w-36">
              {presets.map((p) => item(p, `${family} ${p.label.toLowerCase()}`))}
            </DropdownMenuSubContent>
          </DropdownMenuSub>
        ))}
      </DropdownMenuContent>
    </DropdownMenu>
  );
}

const FIELDS = [
  { label: "X1", title: "Handle 1 time", x: true },
  { label: "Y1", title: "Handle 1 value", x: false },
  { label: "X2", title: "Handle 2 time", x: true },
  { label: "Y2", title: "Handle 2 value", x: false },
] as const;

/**
 * Animate mode, with keys selected: the ease of the segments that start at
 * them. Hold, Linear or Cubic; the presets; a curve preview with two
 * handles; the four cubic-bezier numbers.
 */
export function InterpolationSection() {
  const engine = useEngine();
  const info = useKeyEase();
  const drag = useEaseGesture("Edit curve");
  const scrub = useEaseGesture("Change interpolation");
  if (info.keys === 0) return null;
  if (info.segments === 0) {
    return (
      <PanelSection title="Interpolation">
        <p className="text-muted-foreground">The last key has no interpolation.</p>
      </PanelSection>
    );
  }
  const ease = info.ease;
  const kind = kindOf(ease);
  const preset = info.preset ? easePresets(engine).find((p) => p.name === info.preset) : null;
  const presetLabel = info.mixed
    ? "Mixed"
    : preset
      ? preset.group === "more"
        ? `${preset.family} ${preset.label.toLowerCase()}`
        : preset.label
      : "Custom";
  const numbers: Cubic | null = ease !== null && ease !== "hold" ? cubicOf(ease) : null;
  const withField = (i: number, v: number): Cubic => {
    const next: Cubic = [...(numbers ?? [0, 0, 1, 1])];
    next[i] = v;
    return next;
  };

  return (
    <PanelSection title="Interpolation" className="gap-2" >
      <div data-testid="interpolation" className="flex flex-col gap-2">
        <ToggleGroup
          type="single"
          size="sm"
          variant="outline"
          className="w-full"
          value={kind ?? ""}
          aria-label="Interpolation"
          onValueChange={(v) => {
            if (!v || v === kind) return;
            const next: Ease =
              v === "cubic" ? (numbers && kind === "cubic" ? numbers : [0.42, 0, 0.58, 1]) : (v as "hold" | "linear");
            setSelectedEase(engine, next);
          }}
        >
          <ToggleGroupItem value="hold" className="flex-1 text-xs">
            Hold
          </ToggleGroupItem>
          <ToggleGroupItem value="linear" className="flex-1 text-xs">
            Linear
          </ToggleGroupItem>
          <ToggleGroupItem value="cubic" className="flex-1 text-xs">
            Cubic
          </ToggleGroupItem>
        </ToggleGroup>
        <PresetPicker current={info.preset} label={presetLabel} />
        <div className="flex justify-center">
          <CurvePreview
            ease={ease}
            onDragStart={drag.start}
            onDrag={drag.update}
            onDragEnd={drag.end}
          />
        </div>
        {numbers ? (
          <div className="grid grid-cols-2 gap-1.5">
            {FIELDS.map((f, i) => (
              <NumberField
                key={f.label}
                label={f.label}
                title={f.title}
                value={numbers[i]!}
                step={0.01}
                precision={3}
                {...(f.x ? { min: 0, max: 1 } : {})}
                onCommit={(v) => setSelectedEase(engine, withField(i, v))}
                onScrubStart={scrub.start}
                onScrub={(v) => scrub.update(withField(i, v))}
                onScrubEnd={scrub.end}
              />
            ))}
          </div>
        ) : (
          <p className="text-muted-foreground">
            {info.mixed
              ? "The selected keys have different interpolations."
              : "Hold keeps the value until the next key."}
          </p>
        )}
      </div>
    </PanelSection>
  );
}
