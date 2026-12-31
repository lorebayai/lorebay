import path from "node:path";
import type { Root } from "mdast";
import { visit } from "unist-util-visit";

export interface OutsideLinksOptions {
  docsDir: string;
  repoDir: string;
  githubBaseUrl: string;
}

export const SCHEME_OR_ROOT_RE = /^(?:[a-zA-Z][a-zA-Z0-9+.-]*:|\/\/|\/|#)/;

/** Rewrites a relative Markdown URL that leaves `docsDir` to its GitHub URL, or returns `null`. */
export function rewriteOutsideUrl(
  url: string,
  filePath: string,
  options: OutsideLinksOptions,
): string | null {
  if (!url || SCHEME_OR_ROOT_RE.test(url)) return null;
  const match = /^([^?#]*)([?#].*)?$/.exec(url);
  if (!match?.[1]) return null;

  const targetPath = path.resolve(path.dirname(filePath), match[1]);
  const fromDocs = path.relative(options.docsDir, targetPath);
  const leavesDocs =
    fromDocs === ".." ||
    fromDocs.startsWith(`..${path.sep}`) ||
    path.isAbsolute(fromDocs);
  if (!leavesDocs) return null;

  const fromRepo = path.relative(options.repoDir, targetPath);
  const leavesRepo =
    fromRepo === ".." ||
    fromRepo.startsWith(`..${path.sep}`) ||
    path.isAbsolute(fromRepo);
  if (leavesRepo) return null;

  const repoPath = fromRepo.split(path.sep).join("/");
  return `${options.githubBaseUrl}/${repoPath}${match[2] ?? ""}`;
}

export default function outsideLinksPlugin(options: OutsideLinksOptions) {
  return (tree: Root, file: { path?: string; history?: string[] }) => {
    const filePath = file.path ?? file.history?.[0];
    if (!filePath) return;

    visit(tree, ["link", "definition"], (node) => {
      if (node.type !== "link" && node.type !== "definition") return;
      const rewritten = rewriteOutsideUrl(node.url, filePath, options);
      if (rewritten) {
        node.url = rewritten;
      }
    });
  };
}
