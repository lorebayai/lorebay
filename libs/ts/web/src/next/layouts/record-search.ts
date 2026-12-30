"use client";

import { useTranslations } from "#translator";
import {
  ArrowRight,
  BookOpen,
  File,
  Inbox,
  Layers,
  ListChecks,
  Target,
} from "lucide-react";
import { useEffect, useState } from "react";
import { z } from "zod";
import {
  useAsyncOptions,
  type CommandPaletteGroup,
  type CommandPaletteItem,
} from "@lorebay/ui/command-palette";

import {
  searchHit,
  searchResults,
  type SearchHit,
  type SearchKind,
  type SearchResults,
} from "../../api/search";
import type { RouteId } from "../../routes";
import {
  forgetRecentVisits,
  readRecentVisits,
  recentVisitsChangedEvent,
} from "../../shell/recent-visits";
import { basedRouteHref } from "../../shell/route-navigation";
import { useWebSettings } from "../../shell/web-settings";
import { entryPlace } from "../../views/spaces/knowledge/library/model";

const labelKeys = {
  space: "web.shell.pageTitles.spaces",
  goal: "web.shell.pageNames.goals",
  task: "web.shell.pageNames.tasks",
  knowledge: "web.shell.pageNames.knowledge",
  file: "web.shell.pageNames.files",
  request: "web.shell.search.requests",
} as const;

const moreKeys = {
  space: "web.shell.search.moreSpaces",
  goal: "web.shell.search.moreGoals",
  task: "web.shell.search.moreTasks",
  knowledge: "web.shell.search.moreKnowledge",
  file: "web.shell.search.moreFiles",
  request: "web.shell.search.moreRequests",
} as const;

const icons = {
  space: Layers,
  goal: Target,
  task: ListChecks,
  knowledge: BookOpen,
  file: File,
  request: Inbox,
};

const moreRoutes = {
  space: "namespace",
  goal: "goals",
  task: "tasks",
  knowledge: "knowledge",
  file: "files",
  request: "space",
} as const;

type Named = { readonly id: string; readonly slug: string };
type Scope = { readonly namespace: Named; readonly space?: Named };
type Answer = SearchResults & {
  namespaceId: string;
  spaceId?: string;
  q: string;
  failed: boolean;
};

function hitHref(base: string, namespace: string, hit: SearchHit) {
  const scope = { namespace, space: hit.space.slug };
  const key = hit.key ?? hit.id;
  switch (hit.kind) {
    case "space":
      return basedRouteHref(base, "space", scope);
    case "knowledge":
      return basedRouteHref(base, "knowledge", {
        ...scope,
        path: hit.path ?? hit.id,
      });
    case "file":
      return basedRouteHref(base, "file", { ...scope, path: hit.id });
    default:
      return basedRouteHref(base, hit.kind, { ...scope, key });
  }
}

function moreHref(
  base: string,
  kind: SearchKind,
  { namespace, space }: Scope,
  q: string,
) {
  const route = moreRoutes[kind];
  if (route === "namespace")
    return basedRouteHref(base, route, { namespace: namespace.slug });
  if (!space) return;
  const href = basedRouteHref(base, route, {
    namespace: namespace.slug,
    space: space.slug,
  });
  return (route === "tasks" || route === "knowledge") && href
    ? `${href}?${new URLSearchParams({ q }).toString()}`
    : href;
}

/** Finds the namespace's records for what is typed, the current space's first. */
export function useRecordSearch(
  base: string,
  { namespace, space }: Scope,
  reaches: (route: RouteId) => boolean,
  onRefused: (signal: AbortSignal) => void,
) {
  const t = useTranslations();
  const namespaceId = namespace.id;
  const spaceId = space?.id;
  const { items, status, setQuery, reload } = useAsyncOptions<Answer>(
    async (typed, { signal }) => {
      // The server takes 200 characters; a cut never leaves half a surrogate pair.
      const q = typed
        .trim()
        .slice(0, 200)
        .replace(/[\uD800-\uDBFF]$/u, "");
      if (!q) return [];
      const asked = { namespaceId, spaceId, q };
      // A failure is an answer, so an older one never comes back while it is retried.
      const failure = [{ ...asked, failed: true, groups: [] }];
      const url = new URL(base + "/web/search");
      url.searchParams.set("namespace", namespaceId);
      if (spaceId) url.searchParams.set("space", spaceId);
      url.searchParams.set("q", q);
      try {
        const response = await fetch(url, { signal });
        // A lost namespace or space, or an ended session.
        if ([401, 404].includes(response.status)) onRefused(signal);
        if (response.status !== 200) return failure;
        const { groups } = searchResults.parse(await response.json());
        return [{ ...asked, failed: false, groups }];
      } catch {
        signal.throwIfAborted();
        return failure;
      }
    },
    { minLength: 1 },
  );
  const [latest] = items;
  const answer =
    latest?.namespaceId === namespaceId && latest.spaceId === spaceId
      ? latest
      : undefined;
  const loading = status === "loading";
  const hrefs = new Map<string, string>();
  const found: CommandPaletteGroup[] = [];
  for (const group of answer?.groups ?? []) {
    const label = t(labelKeys[group.kind]);
    const rows: CommandPaletteGroup["items"][number][] = [];
    for (const hit of group.items) {
      const id = `record:${hit.kind}:${hit.id}`;
      const href = reaches(hit.kind)
        ? hitHref(base, namespace.slug, hit)
        : undefined;
      if (!href) continue;
      hrefs.set(id, href);
      const isCurrent = hit.space.id === spaceId;
      rows.push({
        id,
        title: hit.name,
        key: hit.key ?? undefined,
        description:
          hit.kind === "knowledge" && hit.path
            ? entryPlace("", hit.path)
            : undefined,
        trailing:
          hit.kind === "space" || isCurrent ? undefined : hit.space.name,
        current: isCurrent,
        archived: hit.space_archived,
        icon: icons[hit.kind],
      });
    }
    const rest =
      group.more && answer && reaches(moreRoutes[group.kind])
        ? moreHref(base, group.kind, { namespace, space }, answer.q)
        : undefined;
    if (rest) {
      const id = `more:${group.kind}`;
      hrefs.set(id, rest);
      rows.push({
        id,
        title: t(moreKeys[group.kind]),
        icon: ArrowRight,
        more: true,
      });
    }
    if (rows.length)
      found.push({ id: `record:${group.kind}`, label, items: rows });
  }

  return {
    found,
    hrefs,
    pending: loading && !found.length,
    failed: !loading && !!answer?.failed,
    onQueryChange: setQuery,
    retry: reload,
  };
}

const recentResponse = z.object({
  items: z.array(searchHit),
  gone: z.array(z.string()),
});

/** Resolves ID-only recent visits under the current reader's permissions before displaying them. */
export function useRecentVisits(
  base: string,
  viewerId: string,
  { namespace, space }: Scope,
  enabled: boolean,
  allowedSpaceIds: readonly string[],
  reaches: (route: RouteId) => boolean,
) {
  const limit = useWebSettings().lists.recentVisits;
  const [version, setVersion] = useState(0);
  const [resolved, setResolved] = useState<{
    key: string;
    hits: readonly SearchHit[];
  }>();
  const namespaceId = namespace.id;
  const spaceId = space?.id;
  const allowedKey = allowedSpaceIds.join(",");
  const scopeKey = `${viewerId}:${namespaceId}:${allowedKey}`;

  useEffect(() => {
    const refresh = () => {
      setVersion((n) => n + 1);
    };
    window.addEventListener(recentVisitsChangedEvent, refresh);
    return () => {
      window.removeEventListener(recentVisitsChangedEvent, refresh);
    };
  }, []);

  useEffect(() => {
    if (!enabled || !viewerId || !namespaceId) return;
    const stored = readRecentVisits(viewerId, namespaceId, limit);
    const allowed = new Set(allowedKey ? allowedKey.split(",") : []);
    const keep = stored.filter((entry) => allowed.has(entry.spaceId));
    const dropped = stored
      .filter((entry) => !allowed.has(entry.spaceId))
      .map((entry) => entry.id);
    if (dropped.length) forgetRecentVisits(viewerId, namespaceId, dropped);
    if (!keep.length) {
      const clear = () => {
        setResolved({ key: scopeKey, hits: [] });
      };
      const handle = requestAnimationFrame(clear);
      return () => {
        cancelAnimationFrame(handle);
      };
    }
    const controller = new AbortController();
    const url = new URL(base + "/web/search");
    url.searchParams.set("in", "recent");
    url.searchParams.set("namespace", namespaceId);
    url.searchParams.set(
      "items",
      keep
        .map((entry) => `${entry.kind}:${entry.spaceId}:${entry.id}`)
        .join(","),
    );
    void fetch(url, { signal: controller.signal })
      .then(async (response) => {
        if (response.status !== 200) return;
        const parsed = recentResponse.safeParse(await response.json());
        if (!parsed.success || controller.signal.aborted) return;
        if (parsed.data.gone.length)
          forgetRecentVisits(viewerId, namespaceId, parsed.data.gone);
        setResolved({ key: scopeKey, hits: parsed.data.items });
      })
      .catch(() => {
        // Keep last authorized resolution absent on transient failure.
      });
    return () => {
      controller.abort();
    };
  }, [
    base,
    viewerId,
    namespaceId,
    enabled,
    limit,
    scopeKey,
    allowedKey,
    version,
  ]);

  const hits = enabled && resolved?.key === scopeKey ? resolved.hits : [];
  const hrefs = new Map<string, string>();
  const items: CommandPaletteItem[] = [];
  for (const hit of hits) {
    if (!reaches(hit.kind)) continue;
    const href = hitHref(base, namespace.slug, hit);
    if (!href) continue;
    const id = `recent:${hit.kind}:${hit.id}`;
    hrefs.set(id, href);
    const isCurrent = hit.space.id === spaceId;
    items.push({
      id,
      title: hit.name,
      description:
        hit.kind === "knowledge" && hit.path
          ? entryPlace("", hit.path)
          : undefined,
      trailing: hit.kind === "space" || isCurrent ? undefined : hit.space.name,
      current: isCurrent,
      archived: hit.space_archived,
      icon: icons[hit.kind],
    });
  }
  return { items, hrefs };
}
