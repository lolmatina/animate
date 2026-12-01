import { IDBFactory } from "fake-indexeddb";
import { describe, expect, it } from "vitest";

import { IndexedDbProjectStore } from "./project-store";

function store() {
  let time = 1000;
  return new IndexedDbProjectStore(new IDBFactory(), () => (time += 10));
}

describe("IndexedDbProjectStore", () => {
  it("creates, reads, saves and lists projects, newest first", async () => {
    const s = store();
    const a = await s.create("A", '{"a":1}');
    const b = await s.create("B", '{"b":1}');
    expect((await s.list()).map((p) => p.name)).toEqual(["B", "A"]);

    const saved = await s.save(a.id, '{"a":2}');
    expect(saved.modified).toBeGreaterThan(b.modified);
    expect(saved.size).toBe(7);
    expect(saved.created).toBe(a.created);
    expect((await s.list()).map((p) => p.name)).toEqual(["A", "B"]);
    expect(await s.get(a.id)).toEqual({ meta: saved, data: '{"a":2}' });
    expect(await s.get("missing")).toBeNull();
  });

  it("renames, duplicates and deletes", async () => {
    const s = store();
    const a = await s.create("A", "{}");
    await s.rename(a.id, "Renamed");
    const copy = await s.duplicate(a.id, "Renamed copy");
    expect(copy.id).not.toBe(a.id);
    expect((await s.get(copy.id))?.data).toBe("{}");

    await s.delete(a.id);
    expect(await s.get(a.id)).toBeNull();
    expect((await s.list()).map((p) => p.name)).toEqual(["Renamed copy"]);
  });

  it("refuses to save or rename a missing project", async () => {
    const s = store();
    await expect(s.save("missing", "{}")).rejects.toThrow("no longer exists");
    await expect(s.rename("missing", "x")).rejects.toThrow("no longer exists");
    await expect(s.duplicate("missing", "x")).rejects.toThrow("no longer exists");
    expect(await s.list()).toEqual([]);
  });

  it("notifies subscribers after each change", async () => {
    const s = store();
    let calls = 0;
    const off = s.subscribe(() => calls++);
    const a = await s.create("A", "{}");
    await s.save(a.id, "{}");
    off();
    await s.delete(a.id);
    expect(calls).toBe(2);
  });
});
