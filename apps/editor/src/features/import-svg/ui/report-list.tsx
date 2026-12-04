import type { SvgReportItem } from "@/shared/engine";

const GROUPS = [
  { effect: "dropped", title: "Left out" },
  { effect: "approximated", title: "Approximated" },
] as const;

/** An import's report items, grouped into what was left out and what was approximated. */
export function ReportList({ items }: { items: SvgReportItem[] }) {
  if (items.length === 0) {
    return <p className="text-sm text-muted-foreground">Everything in this SVG imports exactly.</p>;
  }
  return (
    <div className="flex max-h-72 flex-col gap-3 overflow-y-auto" data-testid="svg-report">
      {GROUPS.map(({ effect, title }) => {
        const group = items.filter((i) => i.effect === effect);
        if (group.length === 0) return null;
        return (
          <section key={effect} className="flex flex-col gap-1.5">
            <h3 className="text-xs font-medium text-muted-foreground">{title}</h3>
            <ul className="flex flex-col gap-1.5 text-sm">
              {group.map((item) => (
                <li key={item.kind} data-kind={item.kind}>
                  {item.message}
                  {item.ids.length > 0 && (
                    <span className="block truncate text-xs text-muted-foreground">
                      {item.ids.map((id) => `#${id}`).join(", ")}
                      {item.count > item.ids.length && " …"}
                    </span>
                  )}
                </li>
              ))}
            </ul>
          </section>
        );
      })}
    </div>
  );
}
