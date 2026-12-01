import { describe, expect, it } from "vitest";

import type { Layer } from "@/shared/engine";

import { moveFor } from "./drop";

function layer(key: string, children: Layer[] = [], type: Layer["type"] = "rect"): Layer {
  return {
    key,
    id: key,
    name: null,
    type: children.length > 0 ? "group" : type,
    hidden: false,
    locked: false,
    expanded: true,
    clip: false,
    children,
  };
}

// Paint order (bottom first): a, g [b, c], d. Rows show d, g, c, b, a.
const tree = [layer("a"), layer("g", [layer("b"), layer("c")]), layer("d")];

describe("moveFor", () => {
  it("moves among siblings, counting without the moved node", () => {
    // `a` above `d`: the top.
    expect(moveFor(tree, "a", "d", "above")).toEqual({ parent: null, index: 2 });
    // `d` below `a`: the bottom.
    expect(moveFor(tree, "d", "a", "below")).toEqual({ parent: null, index: 0 });
    // `a` below `d`: between g and d.
    expect(moveFor(tree, "a", "d", "below")).toEqual({ parent: null, index: 1 });
  });

  it("moves into and out of groups", () => {
    expect(moveFor(tree, "a", "g", "inside")).toEqual({ parent: "g", index: 2 });
    expect(moveFor(tree, "a", "b", "below")).toEqual({ parent: "g", index: 0 });
    expect(moveFor(tree, "c", "d", "above")).toEqual({ parent: null, index: 3 });
  });

  it("refuses moves that change nothing or are impossible", () => {
    expect(moveFor(tree, "a", "a", "above")).toBeNull();
    // Already right below g.
    expect(moveFor(tree, "a", "g", "below")).toBeNull();
    // Into its own subtree.
    expect(moveFor(tree, "g", "b", "above")).toBeNull();
    // Inside a shape.
    expect(moveFor(tree, "a", "d", "inside")).toBeNull();
    expect(moveFor(tree, "x", "d", "above")).toBeNull();
  });
});
