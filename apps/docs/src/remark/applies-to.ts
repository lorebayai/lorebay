import type { Root } from "mdast";
import { visit } from "unist-util-visit";
import { isAppliesToParagraph } from "../page-text";

interface HastData {
  hProperties?: {
    className?: string[];
    [key: string]: unknown;
  };
}

export default function appliesToPlugin() {
  return (tree: Root) => {
    visit(tree, "paragraph", (node) => {
      if (!isAppliesToParagraph(node)) return;
      const data = (node.data ??= {}) as HastData;
      const props = (data.hProperties ??= {});
      const existing = Array.isArray(props.className) ? props.className : [];
      if (!existing.includes("applies-to")) {
        props.className = [...existing, "applies-to"];
      }
    });
  };
}
