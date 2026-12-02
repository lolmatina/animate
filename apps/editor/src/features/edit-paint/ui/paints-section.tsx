import { Minus, Plus } from "lucide-react";

import { keyStateOf, useAnimate, useToggleKey } from "@/entities/animation";
import { bindField, useNodeEditor, type NodeEditor } from "@/entities/node";
import type { NodeInfo, Paint, StrokeCap, StrokeJoin } from "@/shared/engine";
import {
  Button,
  ColorField,
  KeyToggle,
  NumberField,
  PanelSection,
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/shared/ui";

import {
  newPaint,
  replaced,
  withStopAdded,
  withStopOffset,
  withType,
  type PaintList,
  type PaintType,
} from "../lib/paint";

const TYPES: { value: PaintType; label: string }[] = [
  { value: "solid", label: "Solid" },
  { value: "linear", label: "Linear" },
  { value: "radial", label: "Radial" },
];
const CAPS: StrokeCap[] = ["butt", "round", "square"];
const JOINS: StrokeJoin[] = ["miter", "round", "bevel"];

const NOT_ANIMATABLE = "Not animatable: switch to Design mode to change it";

function Choice<T extends string>({
  value,
  options,
  label,
  disabled,
  onChange,
}: {
  value: T;
  options: { value: T; label: string }[];
  label: string;
  disabled?: boolean;
  onChange: (v: T) => void;
}) {
  return (
    <Select value={value} disabled={disabled} onValueChange={(v) => onChange(v as T)}>
      <SelectTrigger size="sm" aria-label={label} className="h-7 w-full text-xs">
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {options.map((o) => (
          <SelectItem key={o.value} value={o.value} className="text-xs">
            {o.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}

const capitalized = <T extends string>(v: T) => ({
  value: v,
  label: v[0]!.toUpperCase() + v.slice(1),
});

/** Edits of paint `i` of a list: every edit sends the whole list. */
function usePaintEdits(editor: NodeEditor, node: NodeInfo, list: PaintList, i: number) {
  const paints = node[list];
  const patch = (p: Paint) => ({ [list]: replaced(paints, i, p) });
  const what = list === "fills" ? "fill" : "stroke";
  return {
    commit: (p: Paint, label = `Change ${what}`) => editor.commit(patch(p), label),
    field: (label: string, change: (v: number) => Paint) =>
      bindField<number>(editor, `${what} ${label}`, (v) => patch(change(v))),
    color: (label: string, change: (hex: string) => Paint) => ({
      onCommit: (hex: string) => editor.commit(patch(change(hex)), `Change ${what} ${label}`),
      onPickStart: () => editor.begin(`Change ${what} ${label}`),
      onPick: (hex: string) => editor.update(patch(change(hex))),
      onPickEnd: () => editor.end(true),
    }),
  };
}

function PaintEditor({
  node,
  list,
  index,
  editor,
}: {
  node: NodeInfo;
  list: PaintList;
  index: number;
  editor: NodeEditor;
}) {
  const p = node[list][index]!;
  const edit = usePaintEdits(editor, node, list, index);
  const animate = useAnimate();
  const toggleKey = useToggleKey(node.key);
  // Animate mode: colors and widths are keyed; the paint's layout and
  // geometry are not animatable.
  const on = animate.on;
  const fixed = on ? { disabled: true, disabledReason: NOT_ANIMATABLE } : {};
  const keyToggle = (prop: string, label: string) =>
    on && animate.animation !== null ? (
      <KeyToggle state={keyStateOf(node, prop)} label={label} onToggle={() => toggleKey(prop)} />
    ) : null;
  const remove = () =>
    editor.commit(
      { [list]: node[list].filter((_, j) => j !== index) },
      `Remove ${list === "fills" ? "fill" : "stroke"}`,
    );
  const point = (key: "start" | "end" | "center", axis: 0 | 1) => (v: number) => {
    const pt: [number, number] = [...(p[key] ?? [0, 0])];
    pt[axis] = v;
    return { ...p, [key]: pt };
  };

  return (
    <div className="flex flex-col gap-1.5 rounded-md bg-muted/40 p-1.5" data-paint={`${list}.${index}`}>
      <div className="flex items-center gap-1.5">
        <Choice
          label="Paint type"
          value={p.type}
          options={TYPES}
          disabled={on}
          onChange={(t) => edit.commit(withType(p, t, node), "Change paint type")}
        />
        <Button
          variant="ghost"
          size="icon"
          className="size-7 shrink-0"
          aria-label="Remove paint"
          disabled={on}
          onClick={remove}
        >
          <Minus />
        </Button>
      </div>

      {p.type === "solid" && (
        <div className="flex items-center gap-1">
          <ColorField
            className="flex-1"
            value={p.color ?? "#000000"}
            {...edit.color("color", (color) => ({ ...p, color }))}
          />
          {keyToggle(`${list}.${index}.color`, "color")}
        </div>
      )}

      {p.type === "linear" && (
        <div className="grid grid-cols-2 gap-1.5">
          {(["start", "end"] as const).flatMap((key) =>
            ([0, 1] as const).map((axis) => (
              <NumberField
                key={`${key}${axis}`}
                label={`${key === "start" ? "S" : "E"}${axis === 0 ? "x" : "y"}`}
                title={`${key} ${axis === 0 ? "x" : "y"}`}
                value={p[key]?.[axis] ?? 0}
                {...edit.field(key, point(key, axis))}
                {...fixed}
              />
            )),
          )}
        </div>
      )}

      {p.type === "radial" && (
        <div className="grid grid-cols-3 gap-1.5">
          <NumberField label="Cx" title="Center x" value={p.center?.[0] ?? 0} {...edit.field("center", point("center", 0))} {...fixed} />
          <NumberField label="Cy" title="Center y" value={p.center?.[1] ?? 0} {...edit.field("center", point("center", 1))} {...fixed} />
          <NumberField
            label="R"
            title="Radius"
            value={p.radius ?? 0}
            min={0}
            {...edit.field("radius", (radius) => ({ ...p, radius }))}
            {...fixed}
          />
        </div>
      )}

      {p.type !== "solid" && (
        <div className="flex flex-col gap-1">
          {(p.stops ?? []).map((stop, s) => (
            <div key={s} className="flex items-center gap-1">
              <NumberField
                className="w-16 shrink-0"
                label="@"
                title="Stop offset"
                value={stop.offset}
                min={0}
                max={1}
                scale={100}
                precision={0}
                suffix="%"
                {...edit.field("stop offset", (offset) => withStopOffset(p, s, offset))}
              />
              <ColorField
                className="flex-1"
                value={stop.color}
                {...edit.color("stop color", (color) => ({
                  ...p,
                  stops: (p.stops ?? []).map((q, j) => (j === s ? { ...q, color } : q)),
                }))}
              />
              <Button
                variant="ghost"
                size="icon"
                className="size-7 shrink-0"
                aria-label="Remove stop"
                disabled={on || (p.stops?.length ?? 0) <= 1}
                onClick={() =>
                  edit.commit(
                    { ...p, stops: (p.stops ?? []).filter((_, j) => j !== s) },
                    "Remove stop",
                  )
                }
              >
                <Minus />
              </Button>
            </div>
          ))}
          <Button
            variant="ghost"
            size="sm"
            className="h-6 self-start text-xs"
            disabled={on}
            onClick={() => edit.commit(withStopAdded(p), "Add stop")}
          >
            <Plus /> Stop
          </Button>
        </div>
      )}

      {list === "strokes" && (
        <div className="grid grid-cols-3 gap-1.5">
          <NumberField
            label="W"
            title="Stroke width"
            value={p.width ?? 1}
            min={0}
            step={0.5}
            {...edit.field("width", (width) => ({ ...p, width }))}
            adornment={keyToggle(`strokes.${index}.width`, "stroke width")}
          />
          <Choice
            label="Cap"
            value={p.cap ?? "butt"}
            options={CAPS.map(capitalized)}
            disabled={on}
            onChange={(cap) => edit.commit({ ...p, cap }, "Change stroke cap")}
          />
          <Choice
            label="Join"
            value={p.join ?? "miter"}
            options={JOINS.map(capitalized)}
            disabled={on}
            onChange={(join) => edit.commit({ ...p, join }, "Change stroke join")}
          />
        </div>
      )}
    </div>
  );
}

/** A node's fills or strokes. */
export function PaintsSection({ node, list }: { node: NodeInfo; list: PaintList }) {
  const editor = useNodeEditor(node.key);
  const animate = useAnimate();
  const title = list === "fills" ? "Fill" : "Stroke";
  return (
    <PanelSection
      title={title}
      actions={
        <Button
          variant="ghost"
          size="icon"
          className="size-6"
          disabled={animate.on}
          aria-label={`Add ${title.toLowerCase()}`}
          onClick={() =>
            editor.commit({ [list]: [...node[list], newPaint(list)] }, `Add ${title.toLowerCase()}`)
          }
        >
          <Plus />
        </Button>
      }
    >
      {node[list].map((_, i) => (
        <PaintEditor key={i} node={node} list={list} index={i} editor={editor} />
      ))}
    </PanelSection>
  );
}
