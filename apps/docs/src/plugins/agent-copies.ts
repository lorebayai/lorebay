import { mkdir, readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import type {
  DocMetadata,
  LoadedContent,
  LoadedVersion,
} from "@docusaurus/plugin-content-docs";
import type { Plugin } from "@docusaurus/types";
import type { Definition, Image, Link, Root } from "mdast";
import { visit } from "unist-util-visit";
import { appliesTo, firstSentence, parseMarkdown } from "../page-text";
import {
  type OutsideLinksOptions,
  rewriteOutsideUrl,
  SCHEME_OR_ROOT_RE,
} from "../remark/outside-links";

type SidebarItem = LoadedVersion["sidebars"][string][number];

interface DocInfo {
  doc: DocMetadata;
  filePath: string;
  mdPath: string;
  tree: Root;
  raw: string;
}

const HASHED_ASSET_RE = /^(.+)-[0-9a-f]{32}(\.[^.]+)$/;
const EDITION_ONLY = new Set(["Lorebay Cloud only.", "Self-hosted only."]);

function withTrailingSlash(baseUrl: string): string {
  return baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`;
}

function resolveDocFilePath(source: string, siteDir: string): string {
  if (source.startsWith("@site/")) {
    return path.resolve(siteDir, source.slice("@site/".length));
  }
  return path.isAbsolute(source) ? source : path.resolve(siteDir, source);
}

function toMdRoute(permalink: string, base: string): string {
  const rootNoSlash = base.slice(0, -1);
  if (permalink === base || permalink === rootNoSlash) {
    return `${base}index.md`;
  }
  return `${permalink.replace(/\/+$/, "")}.md`;
}

function scanDestinationAfter(
  source: string,
  start: number,
  nodeEnd: number,
  stopAtParen: boolean,
): [number, number] | null {
  let i = start;
  while (i < nodeEnd && /\s/.test(source[i] ?? "")) i += 1;
  if (i >= nodeEnd) return null;

  if (source[i] === "<") {
    const destStart = i + 1;
    for (i = destStart; i < nodeEnd; i += 1) {
      if (source[i] === "\\") i += 1;
      else if (source[i] === ">") return destStart < i ? [destStart, i] : null;
    }
    return null;
  }

  const destStart = i;
  let parenDepth = 0;
  for (; i < nodeEnd; i += 1) {
    const ch = source[i] ?? "";
    if (ch === "\\") {
      i += 1;
    } else if (/\s/.test(ch)) {
      break;
    } else if (stopAtParen && ch === "(") {
      parenDepth += 1;
    } else if (stopAtParen && ch === ")") {
      if (parenDepth === 0) break;
      parenDepth -= 1;
    }
  }
  return destStart < i ? [destStart, i] : null;
}

function findUrlSpan(
  source: string,
  node: Link | Image | Definition,
): [number, number] | null {
  const nodeStart = node.position?.start.offset;
  const nodeEnd = node.position?.end.offset;
  if (nodeStart === undefined || nodeEnd === undefined) return null;

  const isDef = node.type === "definition";
  const nextChar = isDef ? ":" : "(";
  let i =
    node.type === "link"
      ? (node.children.at(-1)?.position?.end.offset ?? nodeStart + 1)
      : nodeStart + (isDef ? 1 : 2);
  let bracketDepth = 0;

  for (; i < nodeEnd; i += 1) {
    const ch = source[i];
    if (ch === "\\") {
      i += 1;
    } else if (!isDef && ch === "[") {
      bracketDepth += 1;
    } else if (ch === "]") {
      if (bracketDepth === 0 && source[i + 1] === nextChar) {
        return scanDestinationAfter(source, i + 2, nodeEnd, !isDef);
      }
      if (bracketDepth > 0) bracketDepth -= 1;
    }
  }
  return null;
}

async function indexEmittedImages(
  outDir: string,
): Promise<Map<string, string[]>> {
  const byName = new Map<string, string[]>();
  let entries: string[];
  try {
    entries = await readdir(path.join(outDir, "assets", "images"));
  } catch {
    return byName;
  }

  for (const entry of entries) {
    const match = HASHED_ASSET_RE.exec(entry);
    if (!match?.[1] || !match[2]) continue;
    const original = `${match[1]}${match[2]}`;
    const list = byName.get(original);
    if (list) list.push(entry);
    else byName.set(original, [entry]);
  }
  return byName;
}

function rewriteCopyUrl(
  url: string,
  nodeType: Link["type"] | Image["type"] | Definition["type"],
  filePath: string,
  base: string,
  outsideOptions: OutsideLinksOptions,
  docRouteByPath: Map<string, string>,
  emittedImages: Map<string, string[]>,
): string | null {
  if (!url || SCHEME_OR_ROOT_RE.test(url)) return null;

  const outside = rewriteOutsideUrl(url, filePath, outsideOptions);
  if (outside) return outside;

  const match = /^([^?#]*)([?#].*)?$/.exec(url);
  if (!match?.[1]) return null;

  const targetPath = path.resolve(path.dirname(filePath), match[1]);
  const suffix = match[2] ?? "";

  if (nodeType === "image") {
    const candidates = emittedImages.get(path.basename(targetPath));
    if (candidates?.length === 1 && candidates[0]) {
      return `${base}assets/images/${candidates[0]}${suffix}`;
    }
    const rel = path
      .relative(outsideOptions.docsDir, targetPath)
      .split(path.sep)
      .join("/");
    return `${base}${rel}${suffix}`;
  }

  const targetMdRoute = docRouteByPath.get(targetPath);
  return targetMdRoute ? `${targetMdRoute}${suffix}` : null;
}

function rewriteMarkdownCopy(
  info: DocInfo,
  base: string,
  outsideOptions: OutsideLinksOptions,
  docRouteByPath: Map<string, string>,
  emittedImages: Map<string, string[]>,
): string {
  const edits: { start: number; end: number; replacement: string }[] = [];

  visit(info.tree, ["link", "definition", "image"], (node) => {
    if (
      node.type !== "link" &&
      node.type !== "definition" &&
      node.type !== "image"
    ) {
      return;
    }
    const rewritten = rewriteCopyUrl(
      node.url,
      node.type,
      info.filePath,
      base,
      outsideOptions,
      docRouteByPath,
      emittedImages,
    );
    if (!rewritten || rewritten === node.url) return;

    const span = findUrlSpan(info.raw, node);
    if (span)
      edits.push({ start: span[0], end: span[1], replacement: rewritten });
  });

  if (edits.length === 0) return info.raw;

  edits.sort((a, b) => a.start - b.start);
  const parts: string[] = [];
  let cursor = 0;
  for (const edit of edits) {
    if (edit.start < cursor) continue;
    parts.push(info.raw.slice(cursor, edit.start), edit.replacement);
    cursor = edit.end;
  }
  parts.push(info.raw.slice(cursor));
  return parts.join("");
}

function formatLlmsEntry(
  docId: string,
  label: string | undefined,
  siteUrl: string,
  docById: Map<string, DocInfo>,
): string | null {
  const info = docById.get(docId);
  if (!info) return null;

  const title = label ?? info.doc.title;
  const fullUrl = `${siteUrl}${info.mdPath}`;
  const edition = appliesTo(info.tree);
  const editionNote = edition && EDITION_ONLY.has(edition) ? edition : null;
  const details = [editionNote, firstSentence(info.tree)]
    .filter(Boolean)
    .join(" ");

  return details
    ? `- [${title}](${fullUrl}): ${details}`
    : `- [${title}](${fullUrl})`;
}

function collectGroupLines(
  items: SidebarItem[],
  siteUrl: string,
  docById: Map<string, DocInfo>,
): string[] {
  const lines: string[] = [];
  for (const item of items) {
    if (item.type === "doc" || item.type === "ref") {
      const line = formatLlmsEntry(item.id, item.label, siteUrl, docById);
      if (line) lines.push(line);
    } else if (item.type === "category") {
      if (item.link?.type === "doc") {
        const line = formatLlmsEntry(
          item.link.id,
          item.label,
          siteUrl,
          docById,
        );
        if (line) lines.push(line);
      }
      lines.push(...collectGroupLines(item.items, siteUrl, docById));
    }
  }
  return lines;
}

function getOrderedParts(
  sidebars: LoadedVersion["sidebars"],
  navbarItems: readonly Record<string, unknown>[] | undefined,
): { id: string; label: string }[] {
  const parts: { id: string; label: string }[] = [];
  const seen = new Set<string>();

  for (const item of navbarItems ?? []) {
    const sidebarId = item.sidebarId;
    if (
      item.type === "docSidebar" &&
      typeof sidebarId === "string" &&
      sidebarId in sidebars
    ) {
      const label = typeof item.label === "string" ? item.label : sidebarId;
      parts.push({ id: sidebarId, label });
      seen.add(sidebarId);
    }
  }

  for (const id of Object.keys(sidebars)) {
    if (!seen.has(id)) parts.push({ id, label: id });
  }
  return parts;
}

function buildLlmsTxt(
  version: LoadedVersion,
  siteUrl: string,
  tagline: string,
  navbarItems: readonly Record<string, unknown>[] | undefined,
  docById: Map<string, DocInfo>,
): string {
  const lines: string[] = ["# Lorebay"];
  if (tagline) lines.push("", `> ${tagline}`);

  for (const part of getOrderedParts(version.sidebars, navbarItems)) {
    const items = version.sidebars[part.id];
    if (!items?.length) continue;

    lines.push("", `## ${part.label}`);

    const openingLines: string[] = [];
    const groups: { label: string; entries: string[] }[] = [];

    for (const item of items) {
      if (item.type === "doc" || item.type === "ref") {
        const line = formatLlmsEntry(item.id, item.label, siteUrl, docById);
        if (line) openingLines.push(line);
      } else if (item.type === "category") {
        const entries = collectGroupLines([item], siteUrl, docById);
        if (entries.length > 0) groups.push({ label: item.label, entries });
      }
    }

    if (openingLines.length > 0) lines.push("", ...openingLines);
    for (const group of groups) {
      lines.push("", `### ${group.label}`, "", ...group.entries);
    }
  }

  lines.push("");
  return lines.join("\n");
}

/** Writes rewritten `.md` copies alongside HTML routes and `llms.txt` at the site root. */
export default function agentCopiesPlugin(
  outsideOptions: OutsideLinksOptions,
): Plugin {
  return {
    name: "lorebay-agent-copies",
    async postBuild({ outDir, siteDir, baseUrl, siteConfig, plugins }) {
      const docsPlugin = plugins.find(
        (plugin) => plugin.name === "docusaurus-plugin-content-docs",
      );
      const version = (docsPlugin?.content as LoadedContent | undefined)
        ?.loadedVersions[0];
      if (!version) return;

      const base = withTrailingSlash(baseUrl);
      const emittedImages = await indexEmittedImages(outDir);
      const docById = new Map<string, DocInfo>();
      const docRouteByPath = new Map<string, string>();

      const docs = await Promise.all(
        version.docs.map(async (doc): Promise<DocInfo> => {
          const filePath = resolveDocFilePath(doc.source, siteDir);
          const raw = await readFile(filePath, "utf8");
          const mdPath = toMdRoute(doc.permalink, base);
          return { doc, filePath, mdPath, tree: parseMarkdown(raw), raw };
        }),
      );

      for (const info of docs) {
        docById.set(info.doc.id, info);
        docRouteByPath.set(info.filePath, info.mdPath);
      }

      await Promise.all(
        docs.map(async (info) => {
          const rewritten = rewriteMarkdownCopy(
            info,
            base,
            outsideOptions,
            docRouteByPath,
            emittedImages,
          );
          const relPath = info.mdPath.startsWith(base)
            ? info.mdPath.slice(base.length)
            : info.mdPath.replace(/^\/+/, "");
          const destPath = path.join(outDir, relPath);
          await mkdir(path.dirname(destPath), { recursive: true });
          await writeFile(destPath, rewritten, "utf8");
        }),
      );

      const siteUrl = siteConfig.url.replace(/\/+$/, "");
      const navbar = siteConfig.themeConfig.navbar as
        { items?: Record<string, unknown>[] } | undefined;
      const llmsTxt = buildLlmsTxt(
        version,
        siteUrl,
        siteConfig.tagline,
        navbar?.items,
        docById,
      );
      await writeFile(path.join(outDir, "llms.txt"), llmsTxt, "utf8");
    },
  };
}
