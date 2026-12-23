"use client";

import {
  ArrowRight,
  BookOpen,
  File,
  Inbox,
  Layers,
  ListChecks,
  Target,
} from "lucide-react";
import { useEffect } from "react";

import {
  useAsyncOptions,
  type CommandPaletteGroup,
} from "@lorebay/ui/command-palette";

import {
  searchResults,
  type SearchHit,
  type SearchKind,
  type SearchResults,
} from "../../api/search";
import { basedRouteHref } from "../../shell/route-navigation";

const words = {
  space: "Spaces",
  goal: "Goals",
  task: "Tasks",
  knowledge: "Knowledge",
  file: "Files",
  request: "Requests",
  more: (kind: string) => `More ${kind}`,
};

const icons = {
  space: Layers,
  goal: Target,
  task: ListChecks,
  knowledge: BookOpen,
  file: File,
  request: Inbox,
};

type Answer = SearchResults & { q: string; space?: string };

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
      // The file page takes a key and redirects to the name's address when that is unambiguous.
      return basedRouteHref(base, "file", { ...scope, path: key });
    default:
      return basedRouteHref(base, hit.kind, { ...scope, key });
  }
}

function moreHref(
  base: string,
  namespace: string,
  kind: SearchKind,
  { q, space }: Answer,
) {
  if (kind === "space") return basedRouteHref(base, "namespace", { namespace });
  if (!space) return;
  const scope = { namespace, space };
  switch (kind) {
    case "goal":
      return basedRouteHref(base, "goals", scope);
    case "task": {
      const href = basedRouteHref(base, "tasks", scope);
      return href && `${href}?${new URLSearchParams({ q }).toString()}`;
    }
    case "knowledge":
      return basedRouteHref(base, "knowledge", scope);
    case "file":
      return basedRouteHref(base, "files", scope);
    case "request":
      return basedRouteHref(base, "space", scope);
  }
}

/** Finds the namespace's records for what is typed, the current space's first. */
export function useRecordSearch(
  base: string,
  namespace: string,
  space: string | undefined,
) {
  const { items, status, setQuery, reload } = useAsyncOptions<Answer>(
    async (typed, { signal }) => {
      // The server takes 200 characters; a cut never leaves half a surrogate pair.
      const q = typed
        .trim()
        .slice(0, 200)
        .replace(/[\uD800-\uDBFF]$/u, "");
      const url = new URL(base + "/web/search");
      url.searchParams.set("namespace", namespace);
      if (space) url.searchParams.set("space", space);
      url.searchParams.set("q", q);
      const response = await fetch(url, { signal });
      if (!response.ok)
        throw new Error(`Search answered ${String(response.status)}.`);
      const answer = searchResults.parse(await response.json());
      return [{ ...answer, q, space }];
    },
    { minLength: 1 },
  );
  useEffect(() => {
    setQuery("");
  }, [namespace, setQuery]);

  const failed = status === "error";
  // The hook keeps the last answer, which belongs to other words once a search fails.
  const answer = failed ? undefined : items[0];
  const hrefs = new Map<string, string>();
  const found: CommandPaletteGroup[] = (answer?.groups ?? []).map((group) => {
    const label = words[group.kind];
    const rows: CommandPaletteGroup["items"][number][] = group.items.map(
      (hit) => {
        const id = `record:${hit.kind}:${hit.id}`;
        const href = hitHref(base, namespace, hit);
        if (href) hrefs.set(id, href);
        return {
          id,
          title: hit.name,
          key: hit.key ?? undefined,
          description: hit.kind === "space" ? undefined : hit.space.name,
          current: hit.space.slug === answer?.space,
          archived: hit.space_archived,
          icon: icons[hit.kind],
        };
      },
    );
    const rest =
      group.more && answer && moreHref(base, namespace, group.kind, answer);
    if (rest) {
      const id = `more:${group.kind}`;
      hrefs.set(id, rest);
      rows.push({ id, title: words.more(label), icon: ArrowRight, more: true });
    }
    return { id: `record:${group.kind}`, label, items: rows };
  });

  return {
    found,
    hrefs,
    pending: status === "loading" && !answer,
    failed,
    onQueryChange: setQuery,
    retry: reload,
  };
}
