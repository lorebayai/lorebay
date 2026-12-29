"use client";

import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { useSearchParams } from "next/navigation";
import { useEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";

import {
  fileSearchAnswerSchema,
  type FileHit,
  type FileHitGroup,
  type FileMatch,
  type FileMatchCount,
  type FileSearchAnswer,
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
  host?: string,
): {
  matchedVersion: number | undefined;
  olderMatch: boolean;
  items: string[];
  secondary: string[];
  duplicateHost: boolean;
} {
  const { match } = file;
  const matchedVersion = match.version ?? file.version;
  const olderMatch =
    match.version !== null &&
    file.version !== undefined &&
    match.version !== file.version;
  const items: string[] = [];
  const secondary: string[] = [];
  if (match.place === "key") {
    items.push(file.key);
  }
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
    secondary.push(
      t("web.files.filesClient.searchedFirst", {
        size: formatSearchedBytes(format, match.searched_bytes),
      }),
    );
  }
  const omitSnippet =
    match.place === "name" || match.place === "key" || match.place === "names";
  const snippet = match.snippet.trim();
  const duplicateHost = Boolean(
    match.place === "link" &&
    host &&
    snippet.toLowerCase() === host.toLowerCase(),
  );
  if (!omitSnippet && snippet !== "" && snippet !== file.title.trim()) {
    items.push(isolate(snippet));
  }
  return { matchedVersion, olderMatch, items, secondary, duplicateHost };
}

interface SearchState {
  readonly requestId: string;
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

function readAddressSort(value: string | null): FileSearchOrder {
  return value === "newest" ? "newest" : "match";
}

type FetchOutcome =
  | { kind: "ok"; data: FileSearchAnswer }
  | { kind: "aborted" }
  | { kind: "error"; status: "failed" | "offline" };

async function fetchSearchPage(
  url: string,
  signal: AbortSignal,
  onRefused: (key: string) => void,
  refusedKey: string,
): Promise<FetchOutcome> {
  try {
    const response = await fetch(url, { signal, cache: "no-store" });
    if (signal.aborted) return { kind: "aborted" };
    if (response.status === 401 || response.status === 404) {
      onRefused(refusedKey);
    }
    if (response.status !== 200) {
      return { kind: "error", status: navigator.onLine ? "failed" : "offline" };
    }
    const body: unknown = await response.json();
    return { kind: "ok", data: fileSearchAnswerSchema.parse(body) };
  } catch {
    if (signal.aborted) return { kind: "aborted" };
    return { kind: "error", status: navigator.onLine ? "failed" : "offline" };
  }
}

export function useFileSearch({
  baseUrl,
  namespaceId,
  spaceId,
  task,
  name,
  canonicalName,
  enabled,
  invalidated,
  revision,
  panelOpen,
  onClearWords,
}: {
  baseUrl: string;
  namespaceId: string;
  spaceId: string;
  task?: string;
  name?: string;
  canonicalName?: string;
  enabled: boolean;
  invalidated?: boolean;
  revision: unknown;
  panelOpen: boolean;
  onClearWords?: () => void;
}) {
  const searchParams = useSearchParams();
  const addressQuery = enabled ? capQuery(searchParams.get("q") ?? "") : "";
  const addressSort = enabled
    ? readAddressSort(searchParams.get("sort"))
    : "match";
  const [query, setQueryState] = useState(addressQuery);
  const [sort, setSortState] = useState<FileSearchOrder>(addressSort);
  const [seenAddress, setSeenAddress] = useState({
    q: addressQuery,
    sort: addressSort,
  });

  if (
    enabled &&
    !panelOpen &&
    (seenAddress.q !== addressQuery || seenAddress.sort !== addressSort)
  ) {
    setSeenAddress({ q: addressQuery, sort: addressSort });
    setQueryState(addressQuery);
    setSortState(addressSort);
  }

  const effectiveSort: FileSearchSort = sort === "newest" ? "newest" : "best";
  const trimmed = query.trim();
  const searching = enabled && !invalidated && trimmed.length > 0;
  const requestKey = `${baseUrl}?${new URLSearchParams({
    namespace: namespaceId,
    space: spaceId,
    ...(task && { task }),
    ...(name && { name }),
    q: trimmed,
    sort: effectiveSort,
  }).toString()}`;

  const [epoch, setEpoch] = useState(0);
  const [state, setState] = useState<SearchState>();
  const requestId = `${requestKey}#${String(epoch)}`;
  const activeIdRef = useRef(requestId);
  const pageControllerRef = useRef<AbortController>(undefined);
  const pendingPageRef = useRef<string>(undefined);
  const refusedRef = useRef<string>(undefined);
  const skipDelayRef = useRef(false);
  const delayMs = useWebSettings().forms.searchDelayMs;
  const refresh = useAppRefresh();

  const onRefused = (key: string) => {
    if (refusedRef.current === key) return;
    refusedRef.current = key;
    refresh();
  };

  // Clear sensitive snippets when the tab hides and recheck access on return.
  useEffect(() => {
    if (!enabled) return;
    const hide = () => {
      pageControllerRef.current?.abort();
      pageControllerRef.current = undefined;
      pendingPageRef.current = undefined;
      flushSync(() => {
        setState(undefined);
      });
    };
    const resume = () => {
      if (document.visibilityState === "hidden") return;
      skipDelayRef.current = true;
      setEpoch((value) => value + 1);
    };
    const onVisibility = () => {
      if (document.visibilityState === "hidden") hide();
      else resume();
    };
    const onPageShow = (event: PageTransitionEvent) => {
      if (event.persisted) resume();
    };
    window.addEventListener("pagehide", hide);
    window.addEventListener("pageshow", onPageShow);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("pagehide", hide);
      window.removeEventListener("pageshow", onPageShow);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [enabled]);

  useEffect(() => {
    activeIdRef.current = requestId;
    pageControllerRef.current?.abort();
    pageControllerRef.current = undefined;
    pendingPageRef.current = undefined;
    if (!searching) return;

    const controller = new AbortController();
    const wait = skipDelayRef.current ? 0 : delayMs;
    skipDelayRef.current = false;
    const askedId = requestId;

    const run = async () => {
      const result = await fetchSearchPage(
        requestKey,
        controller.signal,
        (key) => {
          if (refusedRef.current === key) return;
          refusedRef.current = key;
          refresh();
        },
        requestKey,
      );
      if (result.kind === "aborted" || activeIdRef.current !== askedId) {
        return;
      }
      if (result.kind === "error") {
        setState({
          requestId: askedId,
          requestKey,
          status: result.status,
          groups: [],
          matches: [],
          nextCursor: null,
        });
        return;
      }
      setState({
        requestId: askedId,
        requestKey,
        status: "ready",
        groups: result.data.items,
        matches: result.data.matches,
        nextCursor: result.data.next_cursor,
      });
    };

    const timer = window.setTimeout(() => void run(), wait);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
      pageControllerRef.current?.abort();
      pageControllerRef.current = undefined;
      pendingPageRef.current = undefined;
    };
  }, [searching, requestId, requestKey, revision, delayMs, refresh]);

  function writeAddress(nextQuery: string, nextSort: FileSearchOrder) {
    if (!enabled || panelOpen) return;
    const address = new URL(window.location.href);
    if (canonicalName && name && canonicalName !== name) {
      address.searchParams.set("name", canonicalName);
    }
    if (nextQuery.trim()) {
      address.searchParams.set("q", nextQuery);
      if (nextSort === "newest") address.searchParams.set("sort", "newest");
      else address.searchParams.delete("sort");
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
    setEpoch((value) => value + 1);
    if (!next.trim()) {
      setState(undefined);
      onClearWords?.();
    }
    writeAddress(next, sort);
  }

  function setSort(next: FileSearchOrder) {
    setSortState(next);
    setEpoch((value) => value + 1);
    writeAddress(query, next);
  }

  function retry() {
    if (!searching) return;
    skipDelayRef.current = true;
    setState(undefined);
    setEpoch((value) => value + 1);
  }

  async function loadMore() {
    if (!searching || !state || state.requestId !== requestId) return;
    const cursor = state.nextCursor;
    const askedId = requestId;
    const token = `${askedId}:${cursor ?? ""}`;
    if (!cursor || pendingPageRef.current === token) return;
    pendingPageRef.current = token;
    pageControllerRef.current?.abort();
    const controller = new AbortController();
    pageControllerRef.current = controller;
    setState((prev) =>
      prev?.requestId === askedId && prev.nextCursor === cursor
        ? { ...prev, paging: "loading" }
        : prev,
    );
    const pageUrl = new URL(requestKey);
    pageUrl.searchParams.set("cursor", cursor);
    try {
      const result = await fetchSearchPage(
        pageUrl.href,
        controller.signal,
        onRefused,
        requestKey,
      );
      if (
        result.kind === "aborted" ||
        activeIdRef.current !== askedId ||
        pendingPageRef.current !== token
      ) {
        return;
      }
      if (result.kind === "error") {
        setState((prev) =>
          prev?.requestId === askedId && prev.nextCursor === cursor
            ? { ...prev, paging: result.status }
            : prev,
        );
        return;
      }
      setState((prev) =>
        prev?.requestId === askedId && prev.nextCursor === cursor
          ? {
              ...prev,
              status: "ready",
              groups: mergeFileGroups(prev.groups, result.data.items),
              matches: result.data.matches,
              nextCursor: result.data.next_cursor,
              paging: undefined,
            }
          : prev,
      );
    } finally {
      if (pendingPageRef.current === token) {
        pendingPageRef.current = undefined;
      }
    }
  }

  const current =
    !invalidated && state?.requestId === requestId ? state : undefined;
  const status: FileSearchStatus = !searching
    ? "ready"
    : current
      ? current.status
      : "loading";
  const failedOrOffline = status === "failed" || status === "offline";
  const groups =
    invalidated || failedOrOffline
      ? []
      : current
        ? current.groups
        : (state?.groups ?? []);
  const matches =
    invalidated || failedOrOffline || !current ? [] : current.matches;

  return {
    query,
    setQuery,
    sort,
    setSort,
    effectiveSort,
    searching,
    status,
    groups,
    matches,
    nextCursor: current ? current.nextCursor : null,
    paging: current?.paging,
    hasPreviousResults: groups.length > 0,
    loadMore,
    retry,
  };
}
