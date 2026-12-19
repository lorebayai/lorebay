/** A run that changed since the version before: what it said, and what it says. */
interface Change {
  was?: string;
  now?: string;
}
type Run = string | Change;
export type Text = string | readonly Run[];

export type Block =
  | { id: string; kind: "title"; text: string }
  | { id: string; kind: "lead"; text: Text }
  | { id: string; kind: "heading"; text: string }
  | {
      id: string;
      kind: "table";
      head: readonly string[];
      rows: readonly (readonly Text[])[];
    }
  | { id: string; kind: "answer"; n: number; ask: string; text: Text }
  | { id: string; kind: "field"; label: string; text: Text }
  | { id: string; kind: "text"; text: Text; pre?: boolean; literal?: boolean }
  | {
      id: string;
      kind: "list";
      items: readonly Text[];
      ordered?: boolean;
      start?: number;
    }
  | { id: string; kind: "button"; text: string };

export interface Doc {
  id: string;
  /** The stored file name. */
  name: string;
  title: string;
  pages: readonly (readonly Block[])[];
  /** The file has one version, so its changes cannot be computed. */
  singleVersion?: boolean;
  /** The two result versions the change runs compare, older first. */
  pair?: readonly [number, number];
}

function changed(text: Text) {
  return (
    typeof text !== "string" && text.some((run) => typeof run !== "string")
  );
}

export function blockChanged(block: Block): boolean {
  if (block.kind === "table")
    return block.rows.some((row) => row.some(changed));
  if (block.kind === "list") return block.items.some(changed);
  if (
    block.kind === "title" ||
    block.kind === "heading" ||
    block.kind === "button"
  )
    return false;
  return changed(block.text);
}
