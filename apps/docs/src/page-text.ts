import type { PhrasingContent, Root, RootContent } from "mdast";
import remarkGfm from "remark-gfm";
import remarkParse from "remark-parse";
import { unified } from "unified";

const parser = unified().use(remarkParse).use(remarkGfm);

function extractText(node: PhrasingContent | RootContent): string {
  if ("value" in node && typeof node.value === "string") {
    return node.value;
  }
  if (node.type === "break") {
    return " ";
  }
  if ("children" in node && Array.isArray(node.children)) {
    return (node.children as (PhrasingContent | RootContent)[])
      .map(extractText)
      .join("");
  }
  return "";
}

/** Parses `markdown` as CommonMark with GFM. */
export function parseMarkdown(markdown: string): Root {
  return parser.parse(markdown);
}

/** Returns true when `node` is a paragraph opening with strong text `Applies to:`. */
export function isAppliesToParagraph(node: RootContent): boolean {
  if (node.type !== "paragraph") return false;
  const first = node.children[0];
  if (!first || first.type !== "strong") return false;
  return extractText(first).trim() === "Applies to:";
}

/** Returns the trimmed `**Applies to:**` text when present, or `undefined`. */
export function appliesTo(source: string | Root): string | undefined {
  const tree = typeof source === "string" ? parser.parse(source) : source;
  for (const node of tree.children) {
    if (!isAppliesToParagraph(node)) continue;
    const value = extractText(node)
      .replace(/\s+/g, " ")
      .trim()
      .slice("Applies to:".length)
      .trim();
    return value || undefined;
  }
  return undefined;
}

/** Returns the first sentence of the first body paragraph after `# Heading`, skipping Applies-to. */
export function firstSentence(source: string | Root): string | undefined {
  const tree = typeof source === "string" ? parser.parse(source) : source;
  const h1Index = tree.children.findIndex(
    (node) => node.type === "heading" && node.depth === 1,
  );
  const body = h1Index >= 0 ? tree.children.slice(h1Index + 1) : tree.children;

  for (const node of body) {
    if (node.type !== "paragraph" || isAppliesToParagraph(node)) continue;
    const collapsed = extractText(node).replace(/\s+/g, " ").trim();
    if (!collapsed) continue;
    const match = /^(.+?[.!?])(?:\s|$)/.exec(collapsed);
    return match?.[1] ?? collapsed;
  }

  return undefined;
}
