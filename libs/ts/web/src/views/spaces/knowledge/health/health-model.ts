import { markdownLinks } from "@lorebay/ui/markdown-view";
import type {
  KnowledgeFlag,
  KnowledgeHealthItem,
} from "../../../../api/knowledge";
import { routePath } from "../../../../routes";
import {
  allowedRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { entriesIn, folderHue, type Folder } from "../library/model";
import type { CoverHue } from "@lorebay/ui/cover";

export const fiveGroupFlags = [
  "broken_link",
  "review_date_passed",
  "changed_since_marked_up_to_date",
  "orphaned",
  "unused",
] as const;

export type FiveGroupFlag = (typeof fiveGroupFlags)[number];

const driftFlagSet = new Set<FiveGroupFlag>([
  "changed_since_marked_up_to_date",
  "orphaned",
  "unused",
]);

const uuidPattern =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const keyPattern = /^K-[1-9]\d*$/i;

export function isFiveGroupFlag(
  value: string | undefined,
): value is FiveGroupFlag {
  return (
    value !== undefined && (fiveGroupFlags as readonly string[]).includes(value)
  );
}

export interface HealthGroupRow {
  entry: KnowledgeHealthItem;
  flag: FiveGroupFlag;
  count?: number;
  label: string;
}

export interface HealthGroup {
  flag: FiveGroupFlag;
  rows: readonly HealthGroupRow[];
}

export function entryHasUnusedFlag(
  item: Pick<KnowledgeHealthItem, "flags">,
): boolean {
  return item.flags.some(({ flag }) => flag === "unused");
}

export function entryHasChangeWaiting(
  item: Pick<KnowledgeHealthItem, "flags">,
): boolean {
  return item.flags.some(({ flag }) => flag === "change_waiting");
}

export function entryFlagsForRole(
  flags: readonly KnowledgeFlag[],
  role?: "owner" | "admin" | "contributor" | "viewer",
): readonly KnowledgeFlag[] {
  if (role !== "viewer") return flags;
  return flags.filter(
    ({ flag }) => !isFiveGroupFlag(flag) || !driftFlagSet.has(flag),
  );
}

export function groupHealthItems(
  items: readonly KnowledgeHealthItem[],
  role?: "owner" | "admin" | "contributor" | "viewer",
): HealthGroup[] {
  const byFlag = new Map<FiveGroupFlag, HealthGroupRow[]>();
  for (const code of fiveGroupFlags) {
    if (role === "viewer" && driftFlagSet.has(code)) continue;
    byFlag.set(code, []);
  }
  for (const entry of items) {
    for (const flag of entryFlagsForRole(entry.flags, role)) {
      if (!isFiveGroupFlag(flag.flag)) continue;
      const bucket = byFlag.get(flag.flag);
      if (!bucket) continue;
      bucket.push({
        entry,
        flag: flag.flag,
        count: flag.count,
        label: flag.label,
      });
    }
  }
  return fiveGroupFlags.flatMap((flag) => {
    const rows = byFlag.get(flag);
    return rows && rows.length > 0 ? [{ flag, rows }] : [];
  });
}

export function defaultOpenEntry(
  groups: readonly HealthGroup[],
): { entryId: string; flag: FiveGroupFlag } | undefined {
  for (const group of groups) {
    for (const row of group.rows) {
      if (!entryHasUnusedFlag(row.entry)) {
        return { entryId: row.entry.id, flag: row.flag };
      }
    }
  }
  return undefined;
}

export function entryTopFolder(path: string): string {
  const parts = path.split("/").filter(Boolean);
  return parts.length > 1 ? (parts[0] ?? "") : "";
}

export function entryFolderHue(path: string): CoverHue {
  const top = entryTopFolder(path);
  return top ? folderHue(top) : "rules";
}

function safeDecode(raw: string): string {
  try {
    return decodeURIComponent(raw);
  } catch {
    return raw;
  }
}

function entryCandidates(raw: string): string[] {
  const decoded = safeDecode(raw);
  const out = [decoded];
  const hashIndex = decoded.indexOf("#");
  if (hashIndex >= 0) {
    out.push(decoded.slice(0, hashIndex));
  } else {
    const qIndex = decoded.lastIndexOf("?");
    if (qIndex >= 0 && /^r=\d+$/.test(decoded.slice(qIndex + 1))) {
      out.push(decoded.slice(0, qIndex));
    }
  }
  return out;
}

function shortLinkToken(raw: string, webBase: string): string | undefined {
  if (!webBase) return undefined;
  let parsed: URL;
  let base: URL;
  try {
    const clean = raw.split("#")[0] ?? raw;
    parsed = new URL(clean);
    base = new URL(webBase);
  } catch {
    return undefined;
  }
  if (parsed.protocol !== "http:" && parsed.protocol !== "https:") {
    return undefined;
  }
  if (parsed.origin !== base.origin) return undefined;
  const baseSegments = base.pathname.split("/").filter(Boolean);
  const fullSegments = parsed.pathname.split("/").filter(Boolean);
  if (
    fullSegments.length < baseSegments.length ||
    baseSegments.some((segment, index) => fullSegments[index] !== segment)
  ) {
    return undefined;
  }
  const segments = fullSegments.slice(baseSegments.length);
  if (segments.length === 2 && segments[0] === "k" && segments[1]) {
    return segments[1];
  }
  return undefined;
}

/**
 * Resolves broken link labels from entry Markdown without bare-filename guesses.
 * Omits candidates when cross-space short links or moved paths could cause false positives.
 */
export function resolveBrokenTargets(
  body: string,
  tree: Folder,
  webBase: string,
  serverBrokenCount: number,
): string[] {
  if (serverBrokenCount <= 0 || !body) return [];
  const liveEntries = entriesIn(tree).filter(
    ({ removed, proposed }) => !removed && !proposed,
  );
  const byId = new Set<string>();
  const byKey = new Set<string>();
  const byPath = new Set<string>();
  const byShort = new Set<string>();

  for (const entry of liveEntries) {
    byId.add(entry.id.toLowerCase());
    if (entry.key) byKey.add(entry.key.toUpperCase());
    const slug = entry.slug ?? entry.id;
    const fullPath = [...(entry.canonicalPath ?? []), slug]
      .join("/")
      .toLowerCase();
    if (fullPath) byPath.add(fullPath);
    if (entry.shortLink) {
      const token = shortLinkToken(entry.shortLink, webBase);
      if (token) byShort.add(token);
    }
  }

  const seen = new Set<string>();
  const candidates: { label: string; isShort: boolean }[] = [];

  for (const { name, target } of markdownLinks(body)) {
    const trimmed = target.trim();
    if (!trimmed) continue;
    if (trimmed.startsWith("entry:")) {
      const raw = trimmed.slice("entry:".length);
      const list = entryCandidates(raw);
      const found = list.some((candidate) => {
        if (uuidPattern.test(candidate))
          return byId.has(candidate.toLowerCase());
        if (keyPattern.test(candidate))
          return byKey.has(candidate.toUpperCase());
        return byPath.has(candidate.toLowerCase());
      });
      if (!found) {
        const decoded = list[0] ?? raw;
        const dedupe =
          uuidPattern.test(decoded) || keyPattern.test(decoded)
            ? `e:${decoded}`
            : `e:${decoded.toLowerCase()}`;
        if (!seen.has(dedupe)) {
          seen.add(dedupe);
          candidates.push({
            label: name.trim() || decoded,
            isShort: false,
          });
        }
      }
      continue;
    }

    const token = shortLinkToken(trimmed, webBase);
    if (token && !byShort.has(token)) {
      const dedupe = `s:${token}`;
      if (!seen.has(dedupe)) {
        seen.add(dedupe);
        candidates.push({
          label: name.trim() || trimmed,
          isShort: true,
        });
      }
    }
  }

  if (candidates.length > serverBrokenCount) {
    return [];
  }
  return candidates.map(({ label }) => label);
}

export function knowledgeAddress(
  {
    namespace,
    spaceId,
    spaceSlug,
    navigation,
    webBase,
  }: SceneNavigation & { webBase: string },
  path?: string,
) {
  if (
    !namespace ||
    !spaceId ||
    !spaceSlug ||
    navigation.namespace !== namespace
  )
    return;
  const params = { namespace, space: spaceSlug, ...(path ? { path } : {}) };
  return allowedRouteHref(
    webBase,
    navigation,
    routePath("knowledge", params),
    "knowledge",
    { spaceId, params },
  );
}
