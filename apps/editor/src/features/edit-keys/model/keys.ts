import type { Engine } from "@/shared/engine";

export function selectedKeys(engine: Engine): string[] {
  return JSON.parse(engine.app.selected_keys()) as string[];
}

export function copyKeys(engine: Engine): number {
  const n = engine.app.copy_keys();
  if (n > 0) engine.store.setStatus(n === 1 ? "Copied 1 key" : `Copied ${n} keys`);
  return n;
}

export function pasteKeys(engine: Engine) {
  engine.run((app) => app.paste_keys());
}

export function deleteKeys(engine: Engine) {
  const keys = selectedKeys(engine);
  if (keys.length > 0) engine.apply([{ type: "deleteKeys", keys }]);
}
