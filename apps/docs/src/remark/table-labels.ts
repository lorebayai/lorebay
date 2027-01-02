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
// A component cannot tell that its code sits in a table, so the code is marked.
export default function tableLabelsPlugin() {
  return (tree: Root) => {
    visit(tree, "table", (table) => {
      visit(table, "inlineCode", (code) => {
        const data = (code.data ??= {}) as HastData;
        data.hProperties = { ...data.hProperties, "data-breakable": true };
      });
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
