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
import FilesLoading from "./files-loading";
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

function fileWarnings(t: Translate, file: SpaceFileSummary): string[] {
  const warnings: string[] = [];
  if (!file.link && file.scanned === false) {
    warnings.push(t("web.files.filesClient.notScanned"));
  }
  const work = workState(t, file.state, true);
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

export function FilesClient({
  scene,
  webBase,
  reader,
  space,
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

  const urlQ = searchParams.get("q")?.trim() || undefined;
  const rawSort = searchParams.get("sort");
  const urlSort =
    rawSort === "newest" ? "newest" : rawSort === "best" ? "best" : query.sort;
  const urlTask = searchParams.get("task") || undefined;
  const urlName = searchParams.get("name") || undefined;
  const filterKey = `${urlQ ?? ""}\0${urlSort ?? ""}\0${urlTask ?? ""}\0${urlName ?? ""}`;

  const [draftState, setDraftState] = useState({
    urlQ,
    value: query.q ?? "",
  });
  const draftSearch =
    draftState.urlQ === urlQ ? draftState.value : (urlQ ?? "");
  const setDraftSearch = (value: string) => {
    setDraftState({ urlQ, value });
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
  const [promptCopied, setPromptCopied] = useState(false);
  const refusedUrl = useRef<string | undefined>(undefined);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  );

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
        return { ok: true, data: (await response.json()) as FilesPayload };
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

  function replaceUrl(next: {
    q?: string;
    sort?: "best" | "newest";
    task?: string;
    name?: string;
  }) {
    if (!filesHref) return;
    if (debounceRef.current) clearTimeout(debounceRef.current);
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
    debounceRef.current = setTimeout(() => {
      replaceUrl({ q: value, sort: urlSort, task: urlTask, name: urlName });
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

  const promptText =
    canAct && spaceHref
      ? t("web.files.filesClient.addFilePrompt", {
          name: scene.spaceSlug,
          href: spaceHref,
        })
      : undefined;

  function handleCopyPrompt() {
    if (!promptText) return;
    void navigator.clipboard.writeText(promptText).then(() => {
      setPromptCopied(true);
    });
  }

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

  if (outcome === undefined) return <FilesLoading phone={phone} />;

  const pageError = !outcome || !outcome.ok;
  const payload = outcome?.ok ? outcome.data : undefined;

  if (pageError) {
    return (
      <FilesListView
        spaceId={scene.spaceId}
        phone={phone}
        mode={display.view === "list" ? "list" : "grid"}
        searchValue={draftSearch}
        searchOpenByDefault={Boolean(urlQ)}
        showSearchControl={Boolean(urlQ)}
        showFilterControl={Boolean(urlTask || urlName)}
        activeTask={urlTask}
        onSearchChange={handleSearchChange}
        onSearchSubmit={handleSearchSubmit}
        pinned={pinnedProp}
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

  const displayFacts = display.facts;
  const factChanged = Object.values(displayFacts).some(Boolean);
  const displayChanged =
    display.view !== "grid" ||
    factChanged ||
    Boolean(urlQ && urlSort === "newest");

  const displayProp = {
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
    sorts:
      urlQ && payload?.mode === "search"
        ? {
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
      updateDisplay({ facts: { [id]: shown } });
    },
    changed: displayChanged,
    onReset: () => {
      resetDisplay();
      if (urlQ && urlSort === "newest") {
        replaceUrl({ q: urlQ, sort: "best", task: urlTask, name: urlName });
      }
    },
  };

  const pageIndex = cursorHistory.length - 1;
  const pageSize = payload?.items.length ?? 0;
  const paging = payload
    ? {
        canPrev: pageIndex > 0,
        canNext: payload.next_cursor !== null,
        rangeLabel:
          pageIndex > 0 || payload.next_cursor !== null
            ? t("web.files.filesPage.pageRange", {
                from: pageIndex * lists.largeRows + (pageSize > 0 ? 1 : 0),
                to: pageIndex * lists.largeRows + pageSize,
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
    : undefined;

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
                  amount: format.size(file.match.searched_bytes),
                })
              : undefined,
          warnings: fileWarnings(t, file),
          cover: fileCover(webBase, scene, file, version),
          onOpen: href
            ? () => {
                router.push(href, { scroll: false });
              }
            : undefined,
        };
      }),
    }));
    const matchCounts = payload.matches.map((entry) => ({
      taskId: entry.task_id,
      key: entry.key,
      count: entry.count,
    }));
    const taskChoices: FilesTaskChoice[] = payload.matches.map((entry) => ({
      value: entry.task_id,
      label: `${entry.key} · ${String(entry.count)}`,
    }));
    const isEmptyHits = hitGroups.length === 0;
    return (
      <FilesListView
        spaceId={scene.spaceId}
        phone={phone}
        mode={display.view === "list" ? "list" : "grid"}
        hitGroups={hitGroups}
        matchCounts={matchCounts}
        taskChoices={taskChoices}
        activeTask={urlTask}
        onSelectTask={(taskId) => {
          replaceUrl({ q: urlQ, sort: urlSort, task: taskId, name: urlName });
        }}
        searchValue={draftSearch}
        searchOpenByDefault
        showSearchControl
        showFilterControl={
          Boolean(urlTask || urlName) || taskChoices.length > 0
        }
        onSearchChange={handleSearchChange}
        onSearchSubmit={handleSearchSubmit}
        display={displayProp}
        pinned={pinnedProp}
        paging={isEmptyHits ? undefined : paging}
        empty={
          isEmptyHits
            ? {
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

  const allItems = payload?.items ?? [];
  const filteredItems =
    !fileSearchReleased && draftSearch.trim()
      ? allItems.filter((item) => legacyMatch(item, draftSearch))
      : allItems;

  const taskMap = new Map<string, string>();
  for (const item of allItems) {
    taskMap.set(item.task.task_id, `${item.task.key} · ${item.task.title}`);
  }
  if (urlTask && !taskMap.has(urlTask)) {
    taskMap.set(urlTask, urlTask);
  }
  const taskChoices: FilesTaskChoice[] = Array.from(
    taskMap,
    ([value, label]) => ({
      value,
      label,
    }),
  );

  const isLarge =
    allItems.length > lists.searchAfter || payload?.next_cursor !== null;
  const trulyEmptySpace =
    allItems.length === 0 &&
    payload?.next_cursor === null &&
    pageIndex === 0 &&
    !urlTask &&
    !urlName;
  const emptyFilter =
    !trulyEmptySpace &&
    filteredItems.length === 0 &&
    Boolean(urlTask || urlName || (!fileSearchReleased && draftSearch.trim()));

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
      displayFacts.agent ? (item.agent_name ?? item.added_by?.name) : undefined,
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
            router.push(href, { scroll: false });
          }
        : undefined,
    };
  });

  const connectHref =
    trulyEmptySpace && payload.hasAgent === false && agentsBase
      ? connectToolAddress(agentsBase, scene.namespace, scene.spaceId)
      : undefined;

  return (
    <FilesListView
      spaceId={scene.spaceId}
      phone={phone}
      mode={display.view === "list" ? "list" : "grid"}
      items={listItems}
      taskChoices={taskChoices}
      activeTask={urlTask}
      onSelectTask={(taskId) => {
        replaceUrl({ task: taskId, name: urlName });
      }}
      searchValue={draftSearch}
      searchOpenByDefault={isLarge}
      showSearchControl={!trulyEmptySpace || Boolean(urlTask || urlName)}
      showFilterControl={isLarge || Boolean(urlTask || urlName)}
      onSearchChange={handleSearchChange}
      onSearchSubmit={handleSearchSubmit}
      display={trulyEmptySpace ? undefined : displayProp}
      pinned={pinnedProp}
      paging={trulyEmptySpace || emptyFilter ? undefined : paging}
      empty={
        trulyEmptySpace
          ? {
              kind: "space",
              actionLabel: connectHref
                ? t("web.files.filesPage.connectAi")
                : t("web.files.filesPage.seeTasks"),
              actionHref: connectHref ?? tasksHref,
              copyPrompt: promptText ? handleCopyPrompt : undefined,
              promptCopied,
            }
          : emptyFilter
            ? {
                kind:
                  !fileSearchReleased && draftSearch.trim()
                    ? "query"
                    : "filter",
                query: draftSearch.trim() || fileBasename(urlName ?? ""),
                actionLabel:
                  !fileSearchReleased && draftSearch.trim()
                    ? t("web.files.filesPage.clearSearch")
                    : t("web.files.filesPage.clearFilters"),
                onAction: () => {
                  setDraftSearch("");
                  replaceUrl({});
                },
              }
            : undefined
      }
    />
  );
}
