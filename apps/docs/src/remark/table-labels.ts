import type { Nodes, Root } from "mdast";
import { visit } from "unist-util-visit";

interface HastData {
  hProperties?: Record<string, unknown>;
}

const text = (node: Nodes): string => {
  if ("value" in node) return node.value;
  return "children" in node ? node.children.map(text).join("") : "";
};

// Narrow screens stack table rows, so each cell carries its column's name.
export default function tableLabelsPlugin() {
  return (tree: Root) => {
    visit(tree, "table", (table) => {
      const [head, ...rows] = table.children;
      const labels = head?.children.map(text) ?? [];
      for (const row of rows) {
        row.children.forEach((cell, column) => {
          const data = (cell.data ??= {}) as HastData;
          data.hProperties = {
            ...data.hProperties,
            "data-label": labels[column],
          };
        });
      }
    });
  };
}
