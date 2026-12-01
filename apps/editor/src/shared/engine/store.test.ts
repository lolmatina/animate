import { describe, expect, it } from "vitest";

import type { ChangeSet } from "./contract";
import { ChangeStore } from "./store";

const empty: ChangeSet = {
  artboardList: false,
  artboards: [],
  structure: [],
  nodes: [],
  animations: [],
  selection: false,
  history: false,
  document: false,
  view: false,
  status: null,
};

describe("ChangeStore", () => {
  it("maps change sets to topics", () => {
    const topics = ChangeStore.topics({
      ...empty,
      structure: ["1"],
      nodes: ["7", "8"],
      selection: true,
      view: true,
    });
    expect([...topics].sort()).toEqual(
      ["labels", "layers:1", "node:7", "node:8", "selection", "view"].sort(),
    );
    expect(ChangeStore.topics(empty).size).toBe(0);
    expect(ChangeStore.topics({ ...empty, artboardList: true })).toEqual(
      new Set(["artboards", "labels"]),
    );
  });

  it("notifies only subscribers of touched topics and bumps their versions", () => {
    const store = new ChangeStore();
    const calls: string[] = [];
    store.subscribe("node:1", () => calls.push("node:1"));
    const off = store.subscribe("node:2", () => calls.push("node:2"));
    const before = store.version("node:1");
    const other = store.version("node:2");

    store.publish({ ...empty, nodes: ["1"] });
    expect(calls).toEqual(["node:1"]);
    expect(store.version("node:1")).not.toBe(before);
    expect(store.version("node:2")).toBe(other);

    off();
    store.publish({ ...empty, nodes: ["2"] });
    expect(calls).toEqual(["node:1"]);
  });

  it("keeps the status until cleared, and reset makes everything stale", () => {
    const store = new ChangeStore();
    let statusCalls = 0;
    store.subscribe("status", () => statusCalls++);
    store.publish({ ...empty, status: "opacity must be between 0 and 1" });
    expect(store.status).toBe("opacity must be between 0 and 1");
    store.publish(empty);
    expect(store.status).toBe("opacity must be between 0 and 1");
    store.clearStatus();
    expect(store.status).toBeNull();
    expect(statusCalls).toBe(2);

    const v = store.version("selection");
    let calls = 0;
    store.subscribe("selection", () => calls++);
    store.reset();
    expect(store.version("selection")).not.toBe(v);
    expect(calls).toBe(1);
  });
});
