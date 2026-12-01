import { useEffect, useState } from "react";

import { projectStore, type ProjectMeta } from "@/shared/lib";

export type Loaded<T> =
  | { state: "loading" }
  | { state: "ready"; value: T }
  | { state: "error"; message: string };

function message(err: unknown) {
  return err instanceof Error ? err.message : String(err);
}

/** Re-runs `read` whenever the project store changes. */
function useStoreQuery<T>(read: () => Promise<T>, key: string): Loaded<T> {
  const [result, setResult] = useState<Loaded<T>>({ state: "loading" });
  useEffect(() => {
    let live = true;
    const run = () =>
      read().then(
        (value) => live && setResult({ state: "ready", value }),
        (err: unknown) => live && setResult({ state: "error", message: message(err) }),
      );
    void run();
    const off = projectStore().subscribe(() => void run());
    return () => {
      live = false;
      off();
    };
    // `read` is identified by `key`.
  }, [key]);
  return result;
}

/** Saved projects, most recently modified first. */
export function useProjects(): Loaded<ProjectMeta[]> {
  return useStoreQuery(() => projectStore().list(), "list");
}

/** One project's metadata (null when it does not exist). */
export function useProjectMeta(id: string): Loaded<ProjectMeta | null> {
  return useStoreQuery(async () => (await projectStore().get(id))?.meta ?? null, id);
}

/** "3 minutes ago" for a time in milliseconds. */
export function relativeTime(time: number, now = Date.now()): string {
  const seconds = Math.round((time - now) / 1000);
  const format = new Intl.RelativeTimeFormat(undefined, { numeric: "auto" });
  for (const [unit, size] of [
    ["year", 31_536_000],
    ["month", 2_592_000],
    ["week", 604_800],
    ["day", 86_400],
    ["hour", 3_600],
    ["minute", 60],
  ] as const) {
    if (Math.abs(seconds) >= size) return format.format(Math.round(seconds / size), unit);
  }
  return format.format(0, "second");
}
