"use client";

import { useTranslations } from "#translator";
import { useDisplayChoice } from "@lorebay/ui/display-menu";
import type { FileCoverPreview } from "@lorebay/ui/file-thumbnail";
import { matchesFoldedText, useFormats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { useRouter, useSearchParams } from "next/navigation";
import { useEffect, useMemo, useRef, useState } from "react";

import type {
  FileMatch,
  FileVersionState,
  RankedSpaceFile,
  SpaceFileSummary,
} from "../../api/files";
import { isReleased } from "../../capabilities";
import { useAppRefresh } from "../../shell/navigation";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
  sceneRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { useWebSettings } from "../../shell/web-settings";
import { workState } from "../../views/spaces/files/file-view/work-state";
import {
  FilesListView,
  type ActiveFilterChip,
  type FilesHitGroup,
  type FilesListItem,
  type FilesTaskChoice,
} from "../../views/spaces/files/files-page/files-list-view";
import {
  fileNameKind,
  previewsAsImage,
} from "../../views/spaces/tasks/task-page/files-model";
import {
  fileBasename,
  fileKindLabel,
  filesSearchParams,
  spaceFileDownloadHref,
  spaceFileHref,
  spaceFilesHref,
  type FilesQuery,
} from "./files-data";
import type { FilesPayload } from "./files-read";
import type { OverviewAnswers } from "./overview-data";
import { canActInSpace, type TaskSpaceAccess } from "./task-projection";
import { useFreshRead } from "./use-fresh-read";
import { usePhone } from "./use-phone";
import { useSources } from "./use-sources";

const displayDefaults = {
  view: "grid",
  facts: { task: false, agent: false, size: false, kind: false },
};
const allowedViews = ["grid", "list"] as const;

type ReadOutcome =
  | { readonly ok: true; readonly data: FilesPayload }
  | { readonly ok: false; readonly status: number };

function matchPlaceLabel(t: Translate, match: FileMatch): string {
  switch (match.place) {
    case "agent":
      return t("web.files.filesPage.matchAgent");
    case "description":
      return match.by
        ? t("web.files.filesPage.matchDescriptionBy", { name: match.by })
        : t("web.files.filesPage.matchDescription");
    case "key":
      return t("web.files.filesPage.matchKey");
    case "link":
      return t("web.files.filesPage.matchLink");
    case "link_title":
      return t("web.files.filesPage.matchLinkTitle");
    case "name":
      return t("web.files.filesPage.matchName");
    case "names":
      return t("web.files.filesPage.matchNames");
    case "rendition":
      return t("web.files.filesPage.matchRendition");
    case "task":
      return t("web.files.filesPage.matchTask");
    case "text":
      return t("web.files.filesPage.matchText");
  }
}

function fileWarnings(
  t: Translate,
  file: Pick<SpaceFileSummary, "link" | "scanned" | "state">,
  override?: { readonly scanned?: boolean; readonly state?: FileVersionState },
): string[] {
  const warnings: string[] = [];
  const scanned = override?.scanned ?? file.scanned;
  const state = override?.state ?? file.state;
  if (!file.link && scanned === false) {
    warnings.push(t("web.files.filesClient.notScanned"));
  }
  const work = workState(t, state, true);
  if (work) warnings.push(work);
  return warnings;
}

function fileCover(
  webBase: string,
  scene: {
    namespace: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  },
  file: SpaceFileSummary,
  version?: number,
): FileCoverPreview {
  return {
    kind: file.link ? "link" : fileNameKind(file.title),
    image:
      !file.link && previewsAsImage(file.title)
        ? spaceFileDownloadHref(webBase, scene, file.id, version)
        : undefined,
  };
}

function legacyMatch(item: RankedSpaceFile, query: string): boolean {
  if (!query.trim()) return true;
  return (
    matchesFoldedText(item.task.title, query) ||
    matchesFoldedText(item.task.key, query) ||
    matchesFoldedText(item.title, query) ||
    matchesFoldedText(item.name, query) ||
    (item.summary !== undefined && matchesFoldedText(item.summary, query)) ||
    (item.link !== undefined && matchesFoldedText(item.link.address, query))
  );
}

function openFilePage(href: string) {
  window.location.assign(href);
}

export function FilesClient({
  scene,
  webBase,
  reader,
  space,
  fileCount,
  query,
  readAt,
}: {
  scene: {
    namespace: string;
    namespaceId?: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  };
  webBase: string;
  reader: string;
  space: TaskSpaceAccess & { name: string };
  fileCount: number;
  query: FilesQuery;
  readAt: number;
}) {
  const t = useTranslations();
  const format = useFormats();
  const router = useRouter();
  const searchParams = useSearchParams();
  const refresh = useAppRefresh();
  const phone = usePhone();
  const { forms, lists } = useWebSettings();

  const fileSearchReleased = isReleased(
    "file_search",
    scene.navigation.released,
  );
  const pinsReleased = isReleased("pins", scene.navigation.released);
  const myAgentsReleased = isReleased("my_agents", scene.navigation.released);
  const canAct = canActInSpace(space);
  const namespaceId = scene.namespaceId ?? scene.navigation.namespaceId;
  const personKey = `${namespaceId ?? scene.namespace}:${reader}`;

  const [display, updateDisplay, resetDisplay] = useDisplayChoice({
    listKind: "files",
    person: personKey,
    defaults: displayDefaults,
    allowedViews,
  });

  const rawQ = searchParams.get("q");
  const urlQ = rawQ?.trim() || undefined;
  const explicitQ = rawQ !== null || Boolean(query.explicitQ);
  const rawSort = searchParams.get("sort");
  const urlSort =
    rawSort === "newest" ? "newest" : rawSort === "best" ? "best" : query.sort;
  const urlTask = searchParams.get("task") || undefined;
  const urlName = searchParams.get("name") || undefined;
  const filterKey = `${urlQ ?? ""}\0${urlSort ?? ""}\0${urlTask ?? ""}\0${urlName ?? ""}`;

  const [draftState, setDraftState] = useState<{
    urlQ: string | undefined;
    value: string;
    pending: readonly string[];
  }>({
    urlQ,
    value: query.q ?? "",
    pending: [],
  });
  const isAck =
    draftState.urlQ !== urlQ && draftState.pending.includes(urlQ ?? "");
  const draftSearch =
    draftState.urlQ === urlQ || isAck ? draftState.value : (urlQ ?? "");
  const setDraftSearch = (value: string) => {
    setDraftState((prev) => ({
      urlQ,
      value,
      pending: prev.urlQ === urlQ || isAck ? prev.pending : [],
    }));
  };

  const [cursorState, setCursorState] = useState<{
    key: string;
    history: readonly (string | undefined)[];
  }>({ key: filterKey, history: [undefined] });
  const cursorHistory =
    cursorState.key === filterKey ? cursorState.history : [undefined];
  const setCursorHistory = (
    update: (
      prev: readonly (string | undefined)[],
    ) => readonly (string | undefined)[],
  ) => {
    setCursorState((prev) => {
      const current = prev.key === filterKey ? prev.history : [undefined];
      return { key: filterKey, history: update(current) };
    });
  };
  const activeCursor = cursorHistory[cursorHistory.length - 1];

  const [attempt, setAttempt] = useState(0);
  const [localRetry, setLocalRetry] = useState(0);
  const [promptCopied, setPromptCopied] = useState(false);
  const [pendingJumpTask, setPendingJumpTask] = useState<string | undefined>();
  const [localRead, setLocalRead] = useState<{
    readonly key: string;
    readonly items: readonly RankedSpaceFile[];
    readonly done: boolean;
    readonly failed: boolean;
  }>({ key: "", items: [], done: false, failed: false });
  const refusedUrl = useRef<string | undefined>(undefined);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  );
  const lastExternalQ = useRef<string | undefined>(urlQ);

  useEffect(() => {
    if (lastExternalQ.current !== urlQ) {
      lastExternalQ.current = urlQ;
      if (!isAck && debounceRef.current) {
        clearTimeout(debounceRef.current);
        debounceRef.current = undefined;
      }
    }
  }, [isAck, urlQ]);

  useEffect(
    () => () => {
      if (debounceRef.current) clearTimeout(debounceRef.current);
    },
    [],
  );

  const pinAddresses = useMemo(
    () =>
      new Map<"pins", string>(
        pinsReleased
          ? [
              [
                "pins",
                `${webBase.replace(/\/+$/u, "")}/web/files-pins?${new URLSearchParams(
                  {
                    namespace: namespaceId ?? scene.namespace,
                    space: scene.spaceId,
                  },
                ).toString()}`,
              ],
            ]
          : [],
      ),
    [namespaceId, pinsReleased, scene.namespace, scene.spaceId, webBase],
  );
  const {
    answers: pinAnswers,
    unanswered: pinUnanswered,
    refresh: refreshPins,
  } = useSources<Pick<OverviewAnswers, "pins">>(pinAddresses, readAt);

  const apiUrl = new URL(`${webBase.replace(/\/+$/u, "")}/web/files`);
  apiUrl.search = new URLSearchParams({
    namespace: namespaceId ?? scene.namespace,
    space: scene.spaceId,
    ...(urlQ ? { q: urlQ } : {}),
    ...(urlQ && urlSort === "newest" ? { sort: "newest" } : {}),
    ...(urlTask ? { task: urlTask } : {}),
    ...(urlName ? { name: urlName } : {}),
    ...(activeCursor ? { cursor: activeCursor } : {}),
    ...(!urlQ &&
    !urlTask &&
    !urlName &&
    !activeCursor &&
    canAct &&
    myAgentsReleased
      ? { checkAgent: "1" }
      : {}),
  }).toString();

  const outcome = useFreshRead<ReadOutcome>(
    apiUrl.href,
    `${String(readAt)}:${String(attempt)}`,
    async (signal) => {
      try {
        const response = await fetch(apiUrl, { signal, cache: "no-store" });
        if (!response.ok) return { ok: false, status: response.status };
        const data = (await response.json()) as FilesPayload;
        return { ok: true, data };
      } catch (error) {
        if (error instanceof DOMException && error.name === "AbortError") {
          throw error;
        }
        return { ok: false, status: 0 };
      }
    },
  );

  useEffect(() => {
    if (
      outcome &&
      !outcome.ok &&
      (outcome.status === 401 || outcome.status === 404) &&
      refusedUrl.current !== apiUrl.href
    ) {
      refusedUrl.current = apiUrl.href;
      refresh();
    }
  }, [apiUrl.href, outcome, refresh]);

  const filesHref = spaceFilesHref(webBase, scene) ?? "";
  const tasksHref = sceneRouteHref(webBase, scene, "tasks") ?? "";
  const spaceHref = sceneRouteHref(webBase, scene, "space");
  const agentsBase =
    canAct && myAgentsReleased
      ? allowedRouteHref(
          webBase,
          scene.navigation,
          basedRouteHref(webBase, "my_agents"),
          "my_agents",
        )
      : undefined;

  const isLoading = outcome === undefined;
  const pageError = outcome !== undefined && (!outcome || !outcome.ok);
  const payload = outcome?.ok ? outcome.data : undefined;
  const pageIndex = cursorHistory.length - 1;
  const searchActive = Boolean(urlQ);
  const localQuery = !fileSearchReleased ? draftSearch.trim() : "";
  const spaceIsLarge =
    fileCount > lists.searchAfter ||
    (pageIndex === 0 && Boolean(payload?.next_cursor));

  function replaceUrl(
    next: {
      q?: string;
      sort?: "best" | "newest";
      task?: string;
      name?: string;
    },
    preserveLocal = false,
  ) {
    if (!filesHref) return;
    if (debounceRef.current) clearTimeout(debounceRef.current);
    const trimmed = next.q?.trim() || undefined;
    setDraftState((prev) => ({
      urlQ: trimmed,
      value:
        preserveLocal && !fileSearchReleased ? prev.value : (trimmed ?? ""),
      pending: [],
    }));
    setPendingJumpTask(undefined);
    const target = new URL(filesHref);
    target.search = filesSearchParams(next).toString();
    router.replace(target.pathname + target.search, { scroll: false });
  }

  function handleSearchChange(value: string) {
    setDraftSearch(value);
    if (!fileSearchReleased && !urlQ) return;
    if (debounceRef.current) clearTimeout(debounceRef.current);
    if (!value.trim()) {
      replaceUrl({ task: urlTask, name: urlName });
      return;
    }
    const nextQ = value.trim();
    debounceRef.current = setTimeout(() => {
      setDraftState((prev) => ({
        ...prev,
        pending: [...prev.pending.slice(-4), nextQ],
      }));
      const target = new URL(filesHref);
      target.search = filesSearchParams({
        q: nextQ,
        sort: urlSort,
        task: urlTask,
        name: urlName,
      }).toString();
      router.replace(target.pathname + target.search, { scroll: false });
    }, forms.searchDelayMs);
  }

  function handleSearchSubmit() {
    if (!fileSearchReleased && !urlQ) return;
    replaceUrl({
      q: draftSearch.trim() || undefined,
      sort: urlSort,
      task: urlTask,
      name: urlName,
    });
  }

  const localBaseUrl = new URL(`${webBase.replace(/\/+$/u, "")}/web/files`);
  localBaseUrl.search = new URLSearchParams({
    namespace: namespaceId ?? scene.namespace,
    space: scene.spaceId,
    ...(urlTask ? { task: urlTask } : {}),
    ...(urlName ? { name: urlName } : {}),
  }).toString();
  const localBaseHref = localBaseUrl.href;
  const localReadKey = `${localBaseHref}\0${String(readAt)}\0${String(attempt)}\0${String(localRetry)}`;
  const activeLocal =
    localRead.key === localReadKey
      ? localRead
      : { key: localReadKey, items: [], done: false, failed: false };

  useEffect(() => {
    if (fileSearchReleased || !localQuery) return;
    const controller = new AbortController();
    const collected: RankedSpaceFile[] = [];
    const drain = async (cursor: string | undefined) => {
      const nextUrl = new URL(localBaseHref);
      if (cursor) nextUrl.searchParams.set("cursor", cursor);
      const response = await fetch(nextUrl, {
        cache: "no-store",
        signal: controller.signal,
      });
      if (!response.ok) throw new Error("failed");
      const page = (await response.json()) as FilesPayload;
      if (controller.signal.aborted || page.mode !== "list") return;
      collected.push(...page.items);
      if (page.next_cursor) {
        await drain(page.next_cursor);
      } else {
        setLocalRead({
          key: localReadKey,
          items: [...collected],
          done: true,
          failed: false,
        });
      }
    };
    void drain(undefined).catch(() => {
      if (controller.signal.aborted) return;
      setLocalRead({
        key: localReadKey,
        items: [],
        done: false,
        failed: true,
      });
    });
    return () => {
      controller.abort();
    };
  }, [fileSearchReleased, localBaseHref, localQuery, localReadKey]);

  useEffect(() => {
    if (
      !pendingJumpTask ||
      isLoading ||
      pageError ||
      payload?.mode !== "search"
    ) {
      return;
    }
    const heading = document.getElementById(`task-${pendingJumpTask}`);
    if (heading) {
      heading.scrollIntoView({ behavior: "smooth", block: "start" });
      heading.querySelector("h2")?.focus({ preventScroll: true });
      const clear = () => {
        setPendingJumpTask(undefined);
      };
      queueMicrotask(clear);
      return;
    }
    if (payload.next_cursor) {
      const nextCursor = payload.next_cursor;
      queueMicrotask(() => {
        setCursorState((prev) => {
          const current = prev.key === filterKey ? prev.history : [undefined];
          return {
            key: filterKey,
            history:
              current[current.length - 1] === nextCursor
                ? current
                : [...current, nextCursor],
          };
        });
      });
    } else {
      queueMicrotask(() => {
        setPendingJumpTask(undefined);
      });
    }
  }, [filterKey, isLoading, pageError, payload, pendingJumpTask]);

  const knownTasks = new Map<string, string>();
  const sourceItems =
    !fileSearchReleased && localQuery && activeLocal.done
      ? activeLocal.items
      : payload?.mode === "list"
        ? payload.items
        : [];
  for (const item of sourceItems) {
    knownTasks.set(item.task.task_id, `${item.task.key} · ${item.task.title}`);
  }
  if (payload?.mode === "search") {
    for (const entry of payload.matches) {
      knownTasks.set(entry.task_id, entry.key);
    }
    for (const group of payload.items) {
      knownTasks.set(
        group.task.task_id,
        `${group.task.key} · ${group.task.title}`,
      );
    }
  }

  let resolvedTaskId = urlTask;
  if (urlTask && payload?.mode === "list") {
    const match = payload.items.find(
      (item) => item.task.key === urlTask || item.task.task_id === urlTask,
    );
    if (match) resolvedTaskId = match.task.task_id;
  } else if (urlTask && payload?.mode === "search") {
    const match = payload.matches.find(
      (entry) => entry.key === urlTask || entry.task_id === urlTask,
    );
    if (match) resolvedTaskId = match.task_id;
  }

  const taskChoices: FilesTaskChoice[] = Array.from(
    knownTasks,
    ([value, label]) => ({ value, label }),
  );
  if (resolvedTaskId && !knownTasks.has(resolvedTaskId)) {
    taskChoices.push({ value: resolvedTaskId, label: resolvedTaskId });
  }

  const activeFilters: ActiveFilterChip[] = [
    ...(urlTask
      ? [
          {
            id: "task" as const,
            label: t("web.files.filesPage.filterTaskChip", {
              label:
                (resolvedTaskId && knownTasks.get(resolvedTaskId)) || urlTask,
            }),
            onRemove: () => {
              replaceUrl({ q: urlQ, sort: urlSort, name: urlName }, true);
            },
          },
        ]
      : []),
    ...(urlName
      ? [
          {
            id: "name" as const,
            label: t("web.files.filesPage.filterFileChip", {
              label: fileBasename(urlName),
            }),
            onRemove: () => {
              replaceUrl({ q: urlQ, sort: urlSort, task: urlTask }, true);
            },
          },
        ]
      : []),
  ];

  const pinnedRecords: PinnedRecord[] = (pinAnswers.pins ?? []).map((pin) => ({
    ...pin,
    space: { id: scene.spaceId, name: space.name },
  }));
  const pinnedProp = pinsReleased
    ? {
        records: pinnedRecords,
        failed: pinUnanswered.pins === "failed",
        onRetry: refreshPins,
      }
    : undefined;

  const displayFacts = display.facts;
  const factChanged = Object.values(displayFacts).some(Boolean);
  const displayProp = searchActive
    ? {
        sorts: {
          options: [
            { id: "best", label: t("web.files.filesPage.bestMatch") },
            { id: "newest", label: t("web.files.filesPage.newest") },
          ],
          value: urlSort === "newest" ? "newest" : "best",
          onChange: (id: string) => {
            replaceUrl({
              q: urlQ,
              sort: id === "newest" ? "newest" : "best",
              task: urlTask,
              name: urlName,
            });
          },
        },
        changed: urlSort === "newest",
        onReset: () => {
          replaceUrl({ q: urlQ, sort: "best", task: urlTask, name: urlName });
        },
      }
    : {
        views: !phone
          ? {
              options: [
                { id: "grid", label: t("web.files.filesPage.grid") },
                { id: "list", label: t("web.files.filesPage.list") },
              ],
              value: display.view === "list" ? "list" : "grid",
              onChange: (id: string) => {
                updateDisplay({ view: id });
              },
            }
          : undefined,
        facts: [
          {
            id: "task",
            label: t("web.files.filesPage.factTask"),
            shown: Boolean(displayFacts.task),
          },
          {
            id: "agent",
            label: t("web.files.filesPage.factAgent"),
            shown: Boolean(displayFacts.agent),
          },
          {
            id: "size",
            label: t("web.files.filesPage.factSize"),
            shown: Boolean(displayFacts.size),
          },
          {
            id: "kind",
            label: t("web.files.filesPage.factKind"),
            shown: Boolean(displayFacts.kind),
          },
        ],
        onFactChange: (id: string, shown: boolean) => {
          if (phone && shown) {
            updateDisplay({
              facts: {
                task: false,
                agent: false,
                size: false,
                kind: false,
                [id]: true,
              },
            });
            return;
          }
          updateDisplay({ facts: { [id]: shown } });
        },
        changed: display.view !== "grid" || factChanged,
        onReset: resetDisplay,
      };

  const paging = payload
    ? {
        canPrev: pageIndex > 0,
        canNext: payload.next_cursor !== null,
        rangeLabel:
          pageIndex > 0 || payload.next_cursor !== null
            ? t("web.files.filesPage.pageRange", {
                from:
                  pageIndex * lists.largeRows +
                  (payload.items.length > 0 ? 1 : 0),
                to: pageIndex * lists.largeRows + payload.items.length,
              })
            : undefined,
        onPrev: () => {
          setCursorHistory((prev) =>
            prev.length > 1 ? prev.slice(0, -1) : prev,
          );
        },
        onNext: () => {
          if (payload.next_cursor) {
            const nextCursor = payload.next_cursor;
            setCursorHistory((prev) => [...prev, nextCursor]);
          }
        },
      }
    : pageIndex > 0
      ? {
          canPrev: true,
          onPrev: () => {
            setCursorHistory((prev) =>
              prev.length > 1 ? prev.slice(0, -1) : prev,
            );
          },
        }
      : undefined;

  const baseViewProps = {
    spaceId: scene.spaceId,
    phone,
    mode: display.view === "list" ? ("list" as const) : ("grid" as const),
    activeTask: resolvedTaskId,
    activeFilters,
    taskChoices,
    onSelectTask: (taskId: string | undefined) => {
      replaceUrl({ q: urlQ, sort: urlSort, task: taskId, name: urlName }, true);
    },
    onJumpTask: (taskId: string) => {
      if (payload?.mode === "search" && payload.next_cursor) {
        const nextCursor = payload.next_cursor;
        setPendingJumpTask(taskId);
        setCursorHistory((prev) => [...prev, nextCursor]);
      }
    },
    searchValue: draftSearch,
    searchOpenByDefault: spaceIsLarge || explicitQ || searchActive,
    showSearchControl:
      fileCount > 0 || explicitQ || searchActive || Boolean(urlTask || urlName),
    showFilterControl: spaceIsLarge || Boolean(urlTask || urlName),
    onSearchChange: handleSearchChange,
    onSearchSubmit: handleSearchSubmit,
    pinned: pinnedProp,
  };

  if (pageError) {
    return (
      <FilesListView
        {...baseViewProps}
        paging={paging}
        empty={{
          kind: "error",
          actionLabel: t("web.files.filesPage.loadAgain"),
          onAction: () => {
            refusedUrl.current = undefined;
            setAttempt((value) => value + 1);
          },
        }}
      />
    );
  }

  if (isLoading) {
    return <FilesListView {...baseViewProps} loading display={displayProp} />;
  }

  if (payload?.mode === "search") {
    const hitGroups: FilesHitGroup[] = payload.items.map((group) => ({
      taskId: group.task.task_id,
      key: group.task.key,
      title: group.task.title,
      files: group.files.map((file) => {
        const version = file.match.version ?? file.version ?? undefined;
        const href = spaceFileHref(webBase, scene, file.id, version);
        return {
          id: file.id,
          title: file.title,
          version,
          place: matchPlaceLabel(t, file.match),
          snippet: file.match.snippet,
          searchedLabel:
            file.match.searched_bytes !== null
              ? t("web.files.filesPage.searchedFirst", {
                  amount: format.decimalSize(file.match.searched_bytes),
                })
              : undefined,
          warnings: fileWarnings(t, file, {
            scanned: file.match.scanned,
            state: file.match.state,
          }),
          cover: fileCover(webBase, scene, file, version),
          onOpen: href
            ? () => {
                openFilePage(href);
              }
            : undefined,
        };
      }),
    }));
    const emptyHits = hitGroups.length === 0;
    return (
      <FilesListView
        {...baseViewProps}
        hitGroups={hitGroups}
        matchCounts={payload.matches.map((entry) => ({
          taskId: entry.task_id,
          key: entry.key,
          count: entry.count,
        }))}
        display={displayProp}
        paging={emptyHits && pageIndex === 0 ? undefined : paging}
        empty={
          emptyHits
            ? pageIndex > 0
              ? {
                  kind: "page-empty",
                  actionLabel: t("web.files.filesPage.backToFirstPage"),
                  onAction: () => {
                    setCursorHistory(() => [undefined]);
                  },
                }
              : {
                  kind: "query",
                  query: urlQ,
                  actionLabel: t("web.files.filesPage.clearSearch"),
                  onAction: () => {
                    replaceUrl({ task: urlTask, name: urlName });
                  },
                }
            : undefined
        }
      />
    );
  }

  const allItems = localQuery
    ? activeLocal.done
      ? activeLocal.items
      : []
    : (payload?.items ?? []);
  const filteredItems = localQuery
    ? allItems.filter((item) => legacyMatch(item, localQuery))
    : allItems;
  const legacyIncomplete =
    Boolean(localQuery) && !activeLocal.done && !activeLocal.failed;
  const legacyFailed = Boolean(localQuery) && activeLocal.failed;

  const trulyEmptySpace =
    !localQuery &&
    allItems.length === 0 &&
    payload?.next_cursor === null &&
    pageIndex === 0 &&
    !urlTask &&
    !urlName &&
    !explicitQ;
  const emptyList =
    !trulyEmptySpace &&
    !legacyIncomplete &&
    !legacyFailed &&
    filteredItems.length === 0;

  const listItems: FilesListItem[] = filteredItems.map((item) => {
    const href = spaceFileHref(webBase, scene, item.id, item.version);
    const minutes = Math.max(
      0,
      Math.floor(
        ((payload?.readAt ?? readAt) - Date.parse(item.completed_at)) / 60_000,
      ),
    );
    const facts = [
      displayFacts.task ? `${item.task.key} · ${item.task.title}` : undefined,
      displayFacts.agent ? item.agent_name : undefined,
      displayFacts.size && item.size !== undefined
        ? format.size(item.size)
        : undefined,
      displayFacts.kind ? fileKindLabel(t, item.kind) : undefined,
    ].filter((value): value is string => Boolean(value));
    return {
      id: item.id,
      title: item.title,
      age: format.age(minutes),
      toReview: item.to_review,
      warnings: fileWarnings(t, item),
      facts,
      cover: fileCover(webBase, scene, item, item.version),
      onOpen: href
        ? () => {
            openFilePage(href);
          }
        : undefined,
    };
  });

  const promptText =
    canAct && spaceHref
      ? t("web.files.filesClient.addFilePrompt", {
          name: scene.spaceSlug,
          href: spaceHref,
        })
      : undefined;
  const connectHref =
    trulyEmptySpace && payload.hasAgent === false && agentsBase
      ? connectToolAddress(agentsBase, scene.namespace, scene.spaceId)
      : undefined;

  return (
    <FilesListView
      {...baseViewProps}
      items={listItems}
      display={trulyEmptySpace ? undefined : displayProp}
      notice={
        legacyFailed
          ? {
              text: t("web.files.filesPage.incompleteSearch"),
              actionLabel: t("web.files.filesPage.loadMore"),
              onAction: () => {
                setLocalRetry((value) => value + 1);
              },
            }
          : legacyIncomplete
            ? { text: t("web.files.filesPage.searchingMore") }
            : undefined
      }
      paging={
        trulyEmptySpace || emptyList || Boolean(localQuery) ? undefined : paging
      }
      empty={
        trulyEmptySpace
          ? {
              kind: "space",
              actionLabel: connectHref
                ? t("web.files.filesPage.connectAi")
                : tasksHref
                  ? t("web.files.filesPage.seeTasks")
                  : undefined,
              actionHref: connectHref ?? (tasksHref || undefined),
              copyPrompt: promptText
                ? () => {
                    void navigator.clipboard.writeText(promptText).then(() => {
                      setPromptCopied(true);
                    });
                  }
                : undefined,
              promptCopied,
            }
          : emptyList
            ? pageIndex > 0 && allItems.length === 0
              ? {
                  kind: "page-empty",
                  actionLabel: t("web.files.filesPage.backToFirstPage"),
                  onAction: () => {
                    setCursorHistory(() => [undefined]);
                  },
                }
              : localQuery
                ? {
                    kind: "query",
                    query: localQuery,
                    actionLabel: t("web.files.filesPage.clearSearch"),
                    onAction: () => {
                      setDraftSearch("");
                    },
                  }
                : {
                    kind: "filter",
                    actionLabel: t("web.files.filesPage.clearFilters"),
                    onAction: () => {
                      replaceUrl({});
                    },
                  }
            : undefined
      }
    />
  );
}
