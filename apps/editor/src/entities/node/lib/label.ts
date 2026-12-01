import type { NodeType } from "@/shared/engine";

const TYPE_NAMES: Record<NodeType, string> = {
  group: "Group",
  rect: "Rectangle",
  ellipse: "Ellipse",
  path: "Path",
};

/** The name shown for a node: its name, or its type and ID. */
export function nodeLabel(node: { name: string | null; type: NodeType; id: string }): string {
  return node.name ?? `${TYPE_NAMES[node.type]} ${node.id}`;
}

export function typeName(type: NodeType): string {
  return TYPE_NAMES[type];
}
