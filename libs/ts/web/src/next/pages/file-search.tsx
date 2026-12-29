"use client";

import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { useSearchParams } from "next/navigation";
import { useEffect, useRef, useState } from "react";

import {
  fileSearchAnswerSchema,
  type FileHit,
  type FileHitGroup,
  type FileMatch,
  type FileMatchCount,
  type FileSearchSort,
} from "../../api/files";
import { knowledgeSearchCharacters } from "../../api/knowledge-search";
import { useAppRefresh } from "../../shell/navigation";
import { useWebSettings } from "../../shell/web-settings";

export type FileSearchStatus = "loading" | "ready" | "failed" | "offline";

export type FileSearchOrder = "match" | "newest";

interface GenericGroup<
  File extends { id: string },
  Task extends { task_id: string },
> {
  readonly task: Task;
  readonly files: readonly File[];
}

export function mergeFileGroups<
  Task extends { task_id: string },
  File extends { id: string },
>(
  existing: readonly GenericGroup<File, Task>[],
  incoming: readonly GenericGroup<File, Task>[],
): GenericGroup<File, Task>[] {
  const byTaskId = new Map<
    string,
    { task: Task; files: File[]; ids: Set<string> }
  >();
  const ordered: { task: Task; files: File[]; ids: Set<string> }[] = [];
  const ingest = (group: GenericGroup<File, Task>) => {
    let entry = byTaskId.get(group.task.task_id);
    if (!entry) {
      entry = { task: group.task, files: [], ids: new Set() };
      byTaskId.set(group.task.task_id, entry);
      ordered.push(entry);
    }
    for (const file of group.files) {
      if (entry.ids.has(file.id)) continue;
      entry.ids.add(file.id);
      entry.files.push(file);
    }
  };
  for (const group of existing) ingest(group);
  for (const group of incoming) ingest(group);
  return ordered.map(({ task, files }) => ({ task, files }));
}

function isolate(text: string): string {
  return `\u2068${text}\u2069`;
}

function formatSearchedBytes(format: Formats, bytes: number): string {
  if (bytes % 1_000_000 === 0) return `${format.number(bytes / 1_000_000)} MB`;
  if (bytes % 1_000 === 0) return `${format.number(bytes / 1_000)} KB`;
  return format.size(bytes);
}

function matchPlaceLabel(t: Translate, match: FileMatch): string {
  switch (match.place) {
    case "name":
      return t("web.files.filesClient.matchName");
    case "key":
      return t("web.files.filesClient.matchKey");
    case "task":
      return t("web.files.filesClient.matchTask");
    case "agent":
      return t("web.files.filesClient.matchAgent");
    case "names":
      return t("web.files.filesClient.matchNames");
    case "link":
      return t("web.files.filesClient.matchLink");
    case "link_title":
      return t("web.files.filesClient.matchLinkTitle");
    case "description":
      return match.by
        ? t("web.files.filesClient.matchDescriptionBy", {
            agent: isolate(match.by),
          })
        : t("web.files.filesClient.matchDescription");
    case "rendition":
      return t("web.files.filesClient.matchRendition");
    case "text":
      return t("web.files.filesClient.matchText");
  }
}

export function searchHitMeta(
  t: Translate,
  format: Formats,
  file: Pick<FileHit, "key" | "title" | "version" | "match">,
): {
  matchedVersion: number | undefined;
  olderMatch: boolean;
  items: string[];
} {
  const { match } = file;
  const matchedVersion = match.version ?? file.version;
  const olderMatch =
    match.version !== null &&
    file.version !== undefined &&
    match.version !== file.version;
  const items: string[] = [file.key];
  if (olderMatch && match.version !== null && file.version !== undefined) {
    items.push(
      t("web.files.filesClient.matchedOlderVersion", {
        matched: match.version,
        latest: file.version,
      }),
    );
  }
  items.push(matchPlaceLabel(t, match));
  if (match.searched_bytes !== null) {
    items.push(
      t("web.files.filesClient.searchedFirst", {
        size: formatSearchedBytes(format, match.searched_bytes),
      }),
    );
  }
  const snippet = match.snippet.trim();
  const redundant =
    snippet === "" ||
    snippet === file.title.trim() ||
    (match.place === "key" && snippet === file.key.trim());
  if (!redundant) {
    items.push(isolate(snippet));
  }
  return { matchedVersion, olderMatch, items };
}

interface SearchState {
  readonly requestKey: string;
  readonly status: FileSearchStatus;
  readonly groups: readonly FileHitGroup[];
  readonly matches: readonly FileMatchCount[];
  readonly nextCursor: string | null;
  readonly paging?: "loading" | "failed" | "offline";
}

function capQuery(value: string): string {
  return Array.from(value).slice(0, knowledgeSearchCharacters).join("");
}

function readAddressSort(
  value: string | null,
  ranking: boolean,
): FileSearchOrder {
  if (!ranking) return "newest";
  return value === "newest" ? "newest" : "match";
}

export function useFileSearch({
  baseUrl,
  namespaceId,
  spaceId,
  task,
  name,
  released,
  searchRanking,
  revision,
  panelOpen,
}: {
  baseUrl: string;
  namespaceId: string;
  spaceId: string;
  task?: string;
  name?: string;
  released: boolean;
  searchRanking: boolean;
  revision: unknown;
  panelOpen: boolean;
}) {
  const searchParams = useSearchParams();
  const addressQuery = released ? capQuery(searchParams.get("q") ?? "") : "";
  const addressSort = released
    ? readAddressSort(searchParams.get("sort"), searchRanking)
    : "newest";
  const [query, setQueryState] = useState(addressQuery);
  const [sort, setSortState] = useState<FileSearchOrder>(addressSort);
  const [seenAddress, setSeenAddress] = useState({
    q: addressQuery,
    sort: addressSort,
  });

  if (
    released &&
    !panelOpen &&
    (seenAddress.q !== addressQuery || seenAddress.sort !== addressSort)
  ) {
    setSeenAddress({ q: addressQuery, sort: addressSort });
    setQueryState(addressQuery);
    setSortState(addressSort);
  }

  const effectiveSort: FileSearchSort = searchRanking
    ? sort === "newest"
      ? "newest"
      : "best"
    : "newest";
  const trimmed = query.trim();
  const searching = released && trimmed.length > 0;
  const requestParams = new URLSearchParams({
    namespace: namespaceId,
    space: spaceId,
    ...(task && { task }),
    ...(name && { name }),
    q: trimmed,
    sort: effectiveSort,
  });
  const requestKey = `${baseUrl}?${requestParams.toString()}`;

  const [state, setState] = useState<SearchState>();
  const [attempt, setAttempt] = useState(0);
  const activeKeyRef = useRef(requestKey);
  const refusedRef = useRef<string>(undefined);
  const pendingPageRef = useRef<string>(undefined);
  const delayMs = useWebSettings().forms.searchDelayMs;
  const refresh = useAppRefresh();

  useEffect(() => {
    activeKeyRef.current = requestKey;
  }, [requestKey]);

  useEffect(() => {
    if (!searching) return;
    const controller = new AbortController();
    const { signal } = controller;
    const askedKey = requestKey;

    async function run() {
      try {
        const response = await fetch(askedKey, { signal, cache: "no-store" });
        if (signal.aborted || activeKeyRef.current !== askedKey) return;
        if (
          (response.status === 401 || response.status === 404) &&
          refusedRef.current !== askedKey
        ) {
          refusedRef.current = askedKey;
          refresh();
        }
        if (response.status !== 200) {
          setState({
            requestKey: askedKey,
            status: navigator.onLine ? "failed" : "offline",
            groups: [],
            matches: [],
            nextCursor: null,
          });
          return;
        }
        const body: unknown = await response.json();
        if (activeKeyRef.current !== askedKey) return;
        const parsed = fileSearchAnswerSchema.parse(body);
        setState({
          requestKey: askedKey,
          status: "ready",
          groups: parsed.items,
          matches: parsed.matches,
          nextCursor: parsed.next_cursor,
        });
      } catch {
        if (signal.aborted || activeKeyRef.current !== askedKey) return;
        setState({
          requestKey: askedKey,
          status: navigator.onLine ? "failed" : "offline",
          groups: [],
          matches: [],
          nextCursor: null,
        });
      }
    }

    const timer = window.setTimeout(() => void run(), delayMs);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [searching, requestKey, attempt, revision, delayMs, refresh]);

  function writeAddress(nextQuery: string, nextSort: FileSearchOrder) {
    if (!released || panelOpen) return;
    const address = new URL(window.location.href);
    if (nextQuery.trim()) {
      address.searchParams.set("q", nextQuery);
      if (searchRanking && nextSort === "newest") {
        address.searchParams.set("sort", "newest");
      } else {
        address.searchParams.delete("sort");
      }
    } else {
      address.searchParams.delete("q");
      address.searchParams.delete("sort");
    }
    // Pass null, not history.state, or Next's router never learns the URL.
    window.history.replaceState(null, "", address);
  }

  function setQuery(typed: string) {
    const next = capQuery(typed);
    setQueryState(next);
    if (!next.trim()) setState(undefined);
    writeAddress(next, sort);
  }

  function setSort(next: FileSearchOrder) {
    const allowed: FileSearchOrder = searchRanking ? next : "newest";
    setSortState(allowed);
    writeAddress(query, allowed);
  }

  function retry() {
    if (!searching) return;
    if (state?.requestKey === requestKey && state.paging) {
      void loadMore();
      return;
    }
    setAttempt((count) => count + 1);
  }

  async function loadMore() {
    if (!searching || !state || state.requestKey !== requestKey) return;
    const cursor = state.nextCursor;
    if (!cursor || pendingPageRef.current === requestKey) return;
    const askedKey = requestKey;
    pendingPageRef.current = askedKey;
    setState((prev) =>
      prev?.requestKey === askedKey ? { ...prev, paging: "loading" } : prev,
    );
    const pageUrl = new URL(askedKey);
    pageUrl.searchParams.set("cursor", cursor);
    try {
      const response = await fetch(pageUrl.href, { cache: "no-store" });
      if (activeKeyRef.current !== askedKey) return;
      if (
        (response.status === 401 || response.status === 404) &&
        refusedRef.current !== askedKey
      ) {
        refusedRef.current = askedKey;
        refresh();
      }
      if (response.status !== 200) {
        setState((prev) =>
          prev?.requestKey === askedKey
            ? { ...prev, paging: navigator.onLine ? "failed" : "offline" }
            : prev,
        );
        return;
      }
      const parsed = fileSearchAnswerSchema.parse(await response.json());
      if (activeKeyRef.current !== askedKey) return;
      setState((prev) => {
        if (prev?.requestKey !== askedKey) return prev;
        return {
          ...prev,
          status: "ready",
          groups: mergeFileGroups(prev.groups, parsed.items),
          matches: parsed.matches,
          nextCursor: parsed.next_cursor,
          paging: undefined,
        };
      });
    } catch {
      if (activeKeyRef.current !== askedKey) return;
      setState((prev) =>
        prev?.requestKey === askedKey
          ? { ...prev, paging: navigator.onLine ? "failed" : "offline" }
          : prev,
      );
    } finally {
      if (pendingPageRef.current === askedKey)
        pendingPageRef.current = undefined;
    }
  }

  const current = state?.requestKey === requestKey ? state : undefined;
  const status: FileSearchStatus = !searching
    ? "ready"
    : current
      ? current.status
      : "loading";
  const failedOrOffline = status === "failed" || status === "offline";
  const groups = failedOrOffline
    ? []
    : current
      ? current.groups
      : (state?.groups ?? []);
  const matches = failedOrOffline ? [] : current ? current.matches : [];
  const nextCursor = current ? current.nextCursor : null;
  const paging = current?.paging;

  return {
    query,
    setQuery,
    sort: searchRanking ? sort : ("newest" as const),
    setSort,
    effectiveSort,
    searching,
    status,
    groups,
    matches,
    nextCursor,
    paging,
    hasPreviousResults: groups.length > 0,
    loadMore,
    retry,
  };
}
