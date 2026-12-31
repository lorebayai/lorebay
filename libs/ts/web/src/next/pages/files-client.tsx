"use client";

import { useTranslations } from "#translator";
import { useDisplayChoice } from "@lorebay/ui/display-menu";
import type {
  FileCoverPreview,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import { useFormats } from "@lorebay/ui/format";
import { formatLinkReports } from "@lorebay/ui/link-report-format";
import type { Translate } from "@lorebay/ui/messages";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { useRouter, useSearchParams } from "next/navigation";
import { useEffect, useMemo, useRef, useState } from "react";

import type {
  FileMatch,
  FileVersionState,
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
import { buildTilePreview } from "./tile-preview-view";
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
  version: number | undefined,
  previewsReleased: boolean,
): FileCoverPreview {
  return {
    kind: file.link ? "link" : fileNameKind(file.name),
    image:
      !previewsReleased && !file.link && previewsAsImage(file.name)
        ? spaceFileDownloadHref(webBase, scene, file.id, version)
        : undefined,
  };
}

const gridSizes =
  "(min-width: 1500px) 20vw, (min-width: 1280px) 25vw, (min-width: 1024px) 33vw, 50vw";

function fileTileThumbnail({
  webBase,
  scene,
  payload,
  file,
  version,
  size,
  renderedPx,
  sizes,
  allowPreview = true,
}: {
  webBase: string;
  scene: {
    namespace: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  };
  payload: FilesPayload;
  file: SpaceFileSummary;
  version: number | undefined;
  size: string;
  renderedPx: number;
  sizes: string;
  allowPreview?: boolean;
}): FileThumbnailPreview {
  const legacyCover = fileCover(
    webBase,
    scene,
    file,
    version,
    payload.previewsReleased,
  );
  const entry =
    allowPreview && file.version_id
      ? payload.tilePreviews[file.version_id]
      : undefined;
  return buildTilePreview({
    entry,
    previewsReleased: payload.previewsReleased,
    kind: file.kind,
    name: file.name,
    size,
    webBase,
    namespaceId: payload.namespaceId,
    renderedPx,
    sizes,
    legacyCover,
  });
}

function openFilePage(href: string) {
  window.location.assign(href);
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
  const { forms } = useWebSettings();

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
  const explicitQ = rawQ !== null;
  const rawSort = searchParams.get("sort");
  const urlSort = rawSort === "newest" ? "newest" : "best";
  const urlTask = searchParams.get("task") || undefined;
  const urlName = searchParams.get("name") || undefined;
  const urlCursor = searchParams.get("cursor") || undefined;
  const searchKey = searchParams.toString();
  const filterKey = `${urlQ ?? ""}\0${urlSort}\0${urlTask ?? ""}\0${urlName ?? ""}`;

  const [draft, setDraft] = useState(urlQ ?? query.q ?? "");
  const [attempt, setAttempt] = useState(0);
  const [promptCopied, setPromptCopied] = useState(false);
  const lastSelfNavKeyRef = useRef<string | undefined>(undefined);
  const refusedUrl = useRef<string | undefined>(undefined);
  const debounceRef = useRef<ReturnType<typeof setTimeout> | undefined>(
    undefined,
  );
  const pushedCursorsRef = useRef<{ key: string; cursors: Set<string> }>({
    key: filterKey,
    cursors: new Set(),
  });

  useEffect(() => {
    if (pushedCursorsRef.current.key !== filterKey) {
      pushedCursorsRef.current = { key: filterKey, cursors: new Set() };
    }
  }, [filterKey]);

  // Cancel any pending debounced search on browser Back/Forward or same-tab link clicks
  // (including browsers where blur relatedTarget is null on link clicks).
  useEffect(() => {
    const cancel = () => {
      if (debounceRef.current) {
        clearTimeout(debounceRef.current);
        debounceRef.current = undefined;
      }
    };
    const onLinkClick = (event: MouseEvent) => {
      if (
        event.button !== 0 ||
        event.metaKey ||
        event.ctrlKey ||
        event.shiftKey ||
        event.altKey ||
        !(event.target instanceof Element)
      ) {
        return;
      }
      const link = event.target.closest("a[href]");
      if (
        link &&
        !link.hasAttribute("download") &&
        (!(link instanceof HTMLAnchorElement) ||
          !link.target ||
          link.target === "_self")
      ) {
        cancel();
      }
    };
    window.addEventListener("popstate", cancel);
    document.addEventListener("click", onLinkClick, true);
    return () => {
      window.removeEventListener("popstate", cancel);
      document.removeEventListener("click", onLinkClick, true);
    };
  }, []);

  // Sync the field and cancel stale debounces on external URL changes,
  // while keeping newer drafts across acknowledgments of self-initiated writes.
  useEffect(() => {
    const lastSelf = lastSelfNavKeyRef.current;
    lastSelfNavKeyRef.current = undefined;
    if (lastSelf === searchKey) return;
    if (debounceRef.current) {
      clearTimeout(debounceRef.current);
      debounceRef.current = undefined;
    }
    queueMicrotask(() => {
      setDraft(urlQ ?? "");
    });
  }, [searchKey, urlQ]);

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
    ...(urlCursor ? { cursor: urlCursor } : {}),
    ...(!urlQ &&
    !urlTask &&
    !urlName &&
    !urlCursor &&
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
  const searchActive = Boolean(urlQ);
  const spaceIsLarge = payload?.spaceIsLarge ?? false;
  const hasFiles = payload?.hasFiles ?? false;

  function navigateUrl(
    next: {
      q?: string;
      sort?: "best" | "newest";
      task?: string;
      name?: string;
      cursor?: string;
    },
    mode: "replace" | "push" = "replace",
  ) {
    if (!filesHref) return;
    if (debounceRef.current) clearTimeout(debounceRef.current);
    const target = new URL(filesHref);
    target.search = filesSearchParams(next).toString();
    const nextKey = target.searchParams.toString();
    if (nextKey !== searchKey) lastSelfNavKeyRef.current = nextKey;
    const href = target.pathname + target.search;
    if (mode === "push") router.push(href, { scroll: false });
    else router.replace(href, { scroll: false });
  }

  function clearSearchAndNavigate(next: { task?: string; name?: string }) {
    setDraft("");
    navigateUrl(next, "replace");
  }

  function handleSearchChange(value: string) {
    setDraft(value);
    if (!value.trim()) {
      if (debounceRef.current) {
        clearTimeout(debounceRef.current);
        debounceRef.current = undefined;
      }
      if (fileSearchReleased || urlQ || explicitQ) {
        navigateUrl({ task: urlTask, name: urlName }, "replace");
      }
      return;
    }
    if (!fileSearchReleased) return;
    if (debounceRef.current) clearTimeout(debounceRef.current);
    const nextQ = value.trim();
    debounceRef.current = setTimeout(() => {
      debounceRef.current = undefined;
      navigateUrl(
        { q: nextQ, sort: urlSort, task: urlTask, name: urlName },
        "replace",
      );
    }, forms.searchDelayMs);
  }

  function handleSearchSubmit() {
    if (!fileSearchReleased) return;
    navigateUrl(
      {
        q: draft.trim() || undefined,
        sort: urlSort,
        task: urlTask,
        name: urlName,
      },
      "replace",
    );
  }

  const knownTasks = new Map<string, string>();
  if (payload?.mode === "list") {
    for (const task of payload.tasks ?? []) {
      knownTasks.set(task.task_id, `${task.key} · ${task.title}`);
    }
    if (payload.selectedTask) {
      knownTasks.set(
        payload.selectedTask.task_id,
        `${payload.selectedTask.key} · ${payload.selectedTask.title}`,
      );
    }
    for (const item of payload.items) {
      knownTasks.set(
        item.task.task_id,
        `${item.task.key} · ${item.task.title}`,
      );
    }
  } else if (payload?.mode === "search") {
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
    const taskMatch = payload.tasks?.find(
      (task) => task.key === urlTask || task.task_id === urlTask,
    );
    const selectedMatch =
      payload.selectedTask &&
      (payload.selectedTask.key === urlTask ||
        payload.selectedTask.task_id === urlTask)
        ? payload.selectedTask
        : undefined;
    const itemMatch = payload.items.find(
      (item) => item.task.key === urlTask || item.task.task_id === urlTask,
    );
    if (taskMatch) resolvedTaskId = taskMatch.task_id;
    else if (selectedMatch) resolvedTaskId = selectedMatch.task_id;
    else if (itemMatch) resolvedTaskId = itemMatch.task.task_id;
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
              navigateUrl({ q: urlQ, sort: urlSort, name: urlName }, "replace");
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
              navigateUrl({ q: urlQ, sort: urlSort, task: urlTask }, "replace");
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
            navigateUrl(
              {
                q: urlQ,
                sort: id === "newest" ? "newest" : "best",
                task: urlTask,
                name: urlName,
              },
              "replace",
            );
          },
        },
        changed: urlSort === "newest",
        onReset: () => {
          navigateUrl(
            { q: urlQ, sort: "best", task: urlTask, name: urlName },
            "replace",
          );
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

  const goBack = () => {
    if (urlCursor && pushedCursorsRef.current.cursors.has(urlCursor)) {
      pushedCursorsRef.current.cursors.delete(urlCursor);
      router.back();
      return;
    }
    navigateUrl(
      { q: urlQ, sort: urlSort, task: urlTask, name: urlName },
      "replace",
    );
  };

  const paging = payload
    ? {
        canPrev: Boolean(urlCursor),
        canNext: payload.next_cursor !== null,
        rangeLabel:
          !urlCursor && payload.next_cursor !== null
            ? t("web.files.filesPage.pageRange", {
                from: payload.items.length > 0 ? 1 : 0,
                to: payload.items.length,
              })
            : undefined,
        onPrev: goBack,
        onNext: () => {
          if (payload.next_cursor) {
            pushedCursorsRef.current.cursors.add(payload.next_cursor);
            navigateUrl(
              {
                q: urlQ,
                sort: urlSort,
                task: urlTask,
                name: urlName,
                cursor: payload.next_cursor,
              },
              "push",
            );
          }
        },
      }
    : urlCursor
      ? {
          canPrev: true,
          onPrev: goBack,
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
      navigateUrl(
        { q: urlQ, sort: urlSort, task: taskId, name: urlName },
        "replace",
      );
    },
    onToggleTask: (taskId: string) => {
      navigateUrl(
        {
          q: urlQ,
          sort: urlSort,
          task: resolvedTaskId === taskId ? undefined : taskId,
          name: urlName,
        },
        "replace",
      );
    },
    searchValue: draft,
    hasQuery: Boolean(urlQ || explicitQ),
    searchOpenByDefault: fileSearchReleased && spaceIsLarge,
    showSearchControl: fileSearchReleased
      ? hasFiles || explicitQ || searchActive || Boolean(urlTask || urlName)
      : explicitQ,
    showFilterControl: spaceIsLarge || Boolean(urlTask || urlName),
    onSearchChange: handleSearchChange,
    onSearchSubmit: handleSearchSubmit,
    onSearchFocusChange: (focused: boolean, relatedTarget?: Element | null) => {
      if (
        !focused &&
        relatedTarget?.closest("a[href]") &&
        debounceRef.current
      ) {
        clearTimeout(debounceRef.current);
        debounceRef.current = undefined;
      }
    },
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
        const versionMatches =
          file.match.version === null || file.match.version === file.version;
        const sizeLabel = file.size !== undefined ? format.size(file.size) : "";
        const href = spaceFileHref(webBase, scene, file.id, version);
        const cantOpenText = file.link
          ? formatLinkReports(t, format, file.link.reports)
          : undefined;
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
          cantOpen: cantOpenText ? { text: cantOpenText } : undefined,
          warnings: fileWarnings(t, file, {
            scanned: file.match.scanned,
            state: file.match.state,
          }),
          cover: fileCover(
            webBase,
            scene,
            file,
            version,
            payload.previewsReleased,
          ),
          thumbnail: fileTileThumbnail({
            webBase,
            scene,
            payload,
            file,
            version,
            size: sizeLabel,
            renderedPx: phone ? 36 : 80,
            sizes: phone ? "36px" : "80px",
            allowPreview: versionMatches,
          }),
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
        paging={emptyHits && !urlCursor ? undefined : paging}
        empty={
          emptyHits
            ? urlCursor
              ? {
                  kind: "page-empty",
                  actionLabel: t("web.files.filesPage.backToFirstPage"),
                  onAction: () => {
                    navigateUrl(
                      { q: urlQ, sort: urlSort, task: urlTask, name: urlName },
                      "replace",
                    );
                  },
                }
              : {
                  kind: "query",
                  query: urlQ,
                  actionLabel: t("web.files.filesPage.clearSearch"),
                  onAction: () => {
                    clearSearchAndNavigate({ task: urlTask, name: urlName });
                  },
                }
            : undefined
        }
      />
    );
  }

  const allItems = payload?.items ?? [];
  const trulyEmptySpace =
    allItems.length === 0 &&
    payload?.next_cursor === null &&
    !urlCursor &&
    !urlTask &&
    !urlName &&
    !explicitQ;
  const emptyList = !trulyEmptySpace && allItems.length === 0;

  const listItems: FilesListItem[] = allItems.map((item) => {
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
    const cantOpenText = item.link
      ? formatLinkReports(t, format, item.link.reports)
      : undefined;
    const sizeLabel = item.size !== undefined ? format.size(item.size) : "";
    const previewsReleased = payload?.previewsReleased ?? false;
    const isList = display.view === "list";
    return {
      id: item.id,
      title: item.title,
      age: format.age(minutes),
      toReview: item.to_review,
      cantOpen: cantOpenText ? { text: cantOpenText } : undefined,
      warnings: fileWarnings(t, item),
      facts,
      cover: fileCover(webBase, scene, item, item.version, previewsReleased),
      thumbnail: payload
        ? fileTileThumbnail({
            webBase,
            scene,
            payload,
            file: item,
            version: item.version,
            size: sizeLabel,
            renderedPx: phone ? 36 : isList ? 64 : 240,
            sizes: phone ? "36px" : isList ? "64px" : gridSizes,
          })
        : undefined,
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
      paging={trulyEmptySpace || emptyList ? undefined : paging}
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
            ? urlCursor
              ? {
                  kind: "page-empty",
                  actionLabel: t("web.files.filesPage.backToFirstPage"),
                  onAction: () => {
                    navigateUrl(
                      { q: urlQ, sort: urlSort, task: urlTask, name: urlName },
                      "replace",
                    );
                  },
                }
              : {
                  kind: "filter",
                  actionLabel: t("web.files.filesPage.clearFilters"),
                  onAction: () => {
                    clearSearchAndNavigate({});
                  },
                }
            : undefined
      }
    />
  );
}
