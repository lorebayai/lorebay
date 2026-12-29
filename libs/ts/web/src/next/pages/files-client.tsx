"use client";

import { agentName } from "../../agent-name";
import { useLocale, useTranslations } from "#translator";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import type { LatestResult } from "@lorebay/ui/latest-results";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { Tag } from "@lorebay/ui/tag";
import { formats, matchesFoldedText, useFormats } from "@lorebay/ui/format";
import {
  Archive,
  AudioLines,
  Code2,
  File,
  FileText,
  Film,
  Image,
  Link2,
  Presentation,
  Sheet,
  type LucideIcon,
} from "lucide-react";
import { useRouter } from "next/navigation";
import { useEffect, useEffectEvent, useRef, useState } from "react";

import {
  listSpaceFiles,
  type FileGroup,
  type FileHit,
  type SpaceFileSummary,
} from "../../api/files";
import { isReleased } from "../../capabilities";
import {
  sceneRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { useAppRefresh } from "../../shell/navigation";
import type { SpaceLayout } from "../../views/spaces/spaces/space-layout-editor";
import { fileAttribution } from "../../views/spaces/files/file-attribution";
import { workState } from "../../views/spaces/files/file-view/work-state";
import { FilesListView } from "../../views/spaces/files/files-page/files-list-view";
import { FilesPageView } from "../../views/spaces/files/files-page/files-page-view";
import {
  fileNameKind,
  previewsAsImage,
} from "../../views/spaces/tasks/task-page/files-model";
import { widgetName, widgets } from "../../widgets";
import {
  countFileItems,
  countFilesSummary,
  fileBasename,
  fileKindLabel,
  filesSearchParams,
  resultState,
  spaceActor,
  spaceFileDownloadHref,
  spaceFileHref,
  spaceFilesHref,
  spaceFileRoleLabel,
  type FilesAnswer,
  type FilesQuery,
} from "./files-data";
import {
  mergeFileGroups,
  searchHitMeta,
  useFileSearch,
  type FileSearchOrder,
} from "./file-search";
import { useSpacePanelKept } from "../layouts/space-panel";
import FilesLoading from "./files-loading";
import type { readFiles } from "./files-read";
import { canActInSpace, type TaskSpaceAccess } from "./task-projection";
import { useFreshRead } from "./use-fresh-read";
import { usePhone } from "./use-phone";
import { useSources } from "./use-sources";
import type { OverviewAnswers } from "./overview-data";

const noop = () => {};
// Small spaces show the file list directly instead of the shelf and "All files" link.
const fewFilesThreshold = 5;
const filesLayout = (pinsReleased: boolean): SpaceLayout => ({
  items: [
    { id: "latest", kind: "latest", size: "L" },
    ...(pinsReleased
      ? [{ id: "pinned", kind: "pinned", size: "M" as const }]
      : []),
  ],
});

interface FilesWindow {
  readonly source: FilesAnswer;
  readonly groups: readonly FileGroup[];
  readonly nextCursor: string | null;
  readonly now: number;
  readonly paging?: "loading" | "failed" | "offline";
}

function initialWindow(answer: FilesAnswer, readAt: number): FilesWindow {
  return {
    source: answer,
    groups: answer.items,
    nextCursor: answer.next_cursor,
    now: readAt,
  };
}

function fileKindIcon(kind: string): LucideIcon {
  switch (kind) {
    case "markdown":
    case "plain_text":
    case "pdf":
    case "document":
    case "page":
      return FileText;
    case "csv":
    case "spreadsheet":
      return Sheet;
    case "slides":
      return Presentation;
    case "image":
    case "svg":
      return Image;
    case "video":
      return Film;
    case "audio":
      return AudioLines;
    case "json":
    case "code":
      return Code2;
    case "archive":
      return Archive;
    case "link":
      return Link2;
    default:
      return File;
  }
}

function filterGroupsBySearch(
  groups: readonly FileGroup[],
  search: string,
): readonly FileGroup[] {
  if (!search.trim()) return groups;
  return groups.flatMap((group) => {
    const taskMatches =
      matchesFoldedText(group.task.title, search) ||
      matchesFoldedText(group.task.key, search);
    const matchingFiles = taskMatches
      ? group.files
      : group.files.filter(
          (file) =>
            matchesFoldedText(file.title, search) ||
            matchesFoldedText(file.name, search) ||
            (file.summary !== undefined &&
              matchesFoldedText(file.summary, search)) ||
            (file.link !== undefined &&
              matchesFoldedText(file.link.address, search)),
        );
    return matchingFiles.length > 0
      ? [{ task: group.task, files: matchingFiles }]
      : [];
  });
}

function linkHost(address: string): string {
  return URL.parse(address)?.host ?? address;
}

export function FilesClient({
  scene,
  webBase,
  reader,
  space,
  query,
  readAt,
  searchRanking,
  timeZone,
}: {
  scene: {
    namespace: string;
    spaceId: string;
    spaceSlug: string;
    navigation: RouteNavigation;
  };
  webBase: string;
  reader: string;
  space: TaskSpaceAccess & { name: string };
  query: FilesQuery;
  readAt: number;
  searchRanking: boolean;
  timeZone: string;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const router = useRouter();
  const refresh = useAppRefresh();
  const pinsReleased = isReleased("pins", scene.navigation.released);
  const searchReleased = isReleased("file_search", scene.navigation.released);
  const libraryAvailable = isReleased("space_pages", scene.navigation.released);
  const { panelOpen, activeFileId, activeFilePath } = useSpacePanelKept();
  const openFileRoute = (href: string) => {
    if (panelOpen) router.replace(href, { scroll: false });
    else router.push(href, { scroll: false });
  };
  const phone = usePhone();
  const pinAddresses = new Map<"pins", string>(
    !query.all && pinsReleased
      ? [
          [
            "pins",
            `${webBase.replace(/\/+$/u, "")}/web/files-pins?${new URLSearchParams(
              {
                namespace: scene.navigation.namespaceId ?? scene.namespace,
                space: scene.spaceId,
              },
            ).toString()}`,
          ],
        ]
      : [],
  );
  const {
    answers: pinAnswers,
    unanswered: pinUnanswered,
    refresh: refreshPins,
  } = useSources<Pick<OverviewAnswers, "pins">>(pinAddresses, readAt);
  const filesApiBase = `${webBase.replace(/\/+$/u, "")}/web/files`;
  const url = new URL(filesApiBase);
  url.search = new URLSearchParams({
    namespace: scene.navigation.namespaceId ?? scene.namespace,
    space: scene.spaceId,
    ...(query.task && { task: query.task }),
    ...(query.name && { name: query.name }),
    ...(!query.all && { latest: "1" }),
  }).toString();
  const first = useFreshRead(
    url.href,
    readAt,
    async (signal) => {
      const response = await fetch(url, { signal, cache: "no-store" });
      if (!response.ok) throw new Error("Couldn’t load files.");
      return (await response.json()) as Awaited<ReturnType<typeof readFiles>>;
    },
    { keepOnPop: true },
  );
  const fileSearch = useFileSearch({
    baseUrl: filesApiBase,
    namespaceId: scene.navigation.namespaceId ?? scene.namespace,
    spaceId: scene.spaceId,
    task: query.task,
    name: query.name,
    released: searchReleased,
    searchRanking,
    revision: first,
    panelOpen,
  });
  const [stored, setWindow] = useState<FilesWindow>();
  const pending = useRef<FilesAnswer | undefined>(undefined);
  const current = first
    ? stored?.source === first
      ? stored
      : initialWindow(first, first.readAt)
    : undefined;
  if (current !== stored) setWindow(current);

  const [expanded, setExpanded] = useState<Readonly<Record<string, boolean>>>(
    {},
  );
  const [search, setSearch] = useState("");
  const autoSearchDrain = useEffectEvent(() => {
    void onMoreFiles();
  });
  useEffect(() => {
    if (
      !searchReleased &&
      query.all &&
      search.trim() &&
      current &&
      current.nextCursor !== null &&
      !current.paging
    ) {
      autoSearchDrain();
    }
  }, [searchReleased, query.all, search, current]);
  if (first === undefined) return <FilesLoading />;
  if (!first || !current)
    return <AddressStateView state="error" phone={phone} onRetry={refresh} />;
  const filesHref = spaceFilesHref(webBase, scene) ?? "";
  const spaceHref = sceneRouteHref(webBase, scene, "space");

  function openAllFiles() {
    if (!filesHref || !libraryAvailable) return;
    const url = new URL(filesHref);
    url.search = filesSearchParams({
      all: true,
      ...(fileSearch.searching
        ? {
            q: fileSearch.query,
            sort: fileSearch.sort === "newest" ? "newest" : "best",
          }
        : {}),
    }).toString();
    router.push(url.href, { scroll: false });
  }

  function replaceQuery(next: {
    task?: string;
    name?: string;
    q?: string;
    sort?: "best" | "newest";
    all?: boolean;
  }) {
    if (!filesHref) return;
    const url = new URL(filesHref);
    const nextQ =
      "q" in next
        ? next.q
        : fileSearch.searching
          ? fileSearch.query
          : undefined;
    const nextSort =
      "sort" in next
        ? next.sort
        : fileSearch.searching
          ? fileSearch.sort === "newest"
            ? "newest"
            : "best"
          : undefined;
    url.search = filesSearchParams({
      all:
        next.all ?? (libraryAvailable ? true : Boolean(next.task || next.name)),
      task: next.task,
      name: next.name,
      q: nextQ,
      sort: nextSort,
    }).toString();
    router.replace(url.href, { scroll: false });
  }

  async function onMoreFiles() {
    if (!current) return;
    const cursor = current.nextCursor;
    const { source } = current;
    if (!cursor || pending.current === source) return;
    pending.current = source;
    setWindow({ ...current, paging: "loading" });

    const pageUrl = new URL(url);
    pageUrl.searchParams.delete("latest");
    pageUrl.searchParams.set("cursor", cursor);

    try {
      const response = await fetch(pageUrl, { cache: "no-store" });
      if (!response.ok) throw new Error("Couldn’t load more files.");
      const page = listSpaceFiles.answer.parse(await response.json());
      const now = Date.now();
      setWindow((value) => {
        if (value?.source !== source) return value;
        return {
          ...value,
          groups: mergeFileGroups(value.groups, page.items),
          nextCursor: page.next_cursor,
          now,
          paging: undefined,
        };
      });
    } catch {
      const paging = navigator.onLine ? "failed" : "offline";
      setWindow((value) =>
        value?.source === source ? { ...value, paging } : value,
      );
    } finally {
      if (pending.current === source) pending.current = undefined;
    }
  }

  const latestCards: LatestResult[] = first.results.flatMap((result) => {
    const { task } = result;
    const chosen = result.files.find((file) => !file.link);
    const href =
      chosen && spaceFileHref(webBase, scene, chosen.id, chosen.version);
    if (!chosen) return [];
    const minutes = Math.max(
      0,
      Math.floor((current.now - Date.parse(result.delivered_at)) / 60_000),
    );
    const actor = {
      ...spaceActor(result.agent.name),
      name: agentName(t, result.agent.name, result.agent.sponsor, reader),
    };
    const kindLabel = fileKindLabel(t, chosen.kind);
    const facts = chosen.size !== undefined ? format.size(chosen.size) : "";
    const isImage = previewsAsImage(chosen.title);
    return [
      {
        id: chosen.id,
        taskKey: task.key,
        title: task.title,
        href: href ?? "",
        space: { id: result.space.id, name: space.name },
        goal: "",
        agent: {
          name: actor.name,
          letter: actor.letter,
          tone: actor.tone,
          harness: result.agent.vendor?.name,
        },
        file: {
          name: chosen.title,
          kind: kindLabel,
          facts,
          preview: isImage
            ? {
                kind: "image" as const,
                src: spaceFileDownloadHref(
                  webBase,
                  scene,
                  chosen.id,
                  chosen.version,
                ),
              }
            : {
                kind: "kind" as const,
                icon: fileKindIcon(chosen.kind),
                extension: kindLabel,
                size: facts,
              },
        },
        review: resultState(result),
        waitsOnId: result.waits_on_you ? reader : undefined,
        age: format.age(minutes),
        ageMinutes: minutes,
        deliveredOn: formats(locale, timeZone).isoDay(result.delivered_at),
      },
    ];
  });

  const emptySpace =
    first.items.length === 0 &&
    latestCards.length === 0 &&
    !query.task &&
    !query.name;
  const prompt =
    canActInSpace(space) && spaceHref
      ? t("web.files.filesClient.addFilePrompt", {
          name: scene.spaceSlug,
          href: spaceHref,
        })
      : undefined;
  const today = formats(locale, timeZone).isoDay(current.now);

  const activeSearch = fileSearch.searching;
  const optionGroups: readonly {
    readonly task: FileGroup["task"];
    readonly files: readonly SpaceFileSummary[];
  }[] = activeSearch
    ? mergeFileGroups(current.groups, fileSearch.groups)
    : current.groups;

  const titleCounts = new Map<string, number>();
  for (const { task } of optionGroups) {
    titleCounts.set(task.title, (titleCounts.get(task.title) ?? 0) + 1);
  }
  const taskLabel = (task: FileGroup["task"]) =>
    (titleCounts.get(task.title) ?? 0) > 1
      ? `${task.title} (${task.key})`
      : task.title;

  const selectedTask = query.task
    ? optionGroups.find(
        ({ task }) => task.key === query.task || task.task_id === query.task,
      )?.task
    : undefined;
  const taskOptions = query.task
    ? [
        {
          value: selectedTask ? selectedTask.task_id : query.task,
          label: selectedTask ? taskLabel(selectedTask) : query.task,
        },
      ]
    : optionGroups.map(({ task }) => ({
        value: task.task_id,
        label: taskLabel(task),
      }));

  const fields: FilterField[] = [
    ...(taskOptions.length
      ? [
          {
            id: "task",
            label: t("web.files.filesClient.filterTask"),
            single: true,
            options: taskOptions,
          },
        ]
      : []),
    ...(query.name
      ? [
          {
            id: "name",
            label: t("web.files.filesClient.filterFile"),
            single: true,
            options: [{ value: query.name, label: fileBasename(query.name) }],
          },
        ]
      : []),
  ];

  const filters: FilterSelections = {
    ...(query.task
      ? { task: [selectedTask ? selectedTask.task_id : query.task] }
      : {}),
    ...(query.name ? { name: [query.name] } : {}),
  };

  const count =
    current.nextCursor === null ? countFilesSummary(t, current.groups) : "";
  const filteredGroups = activeSearch
    ? fileSearch.groups
    : searchReleased
      ? current.groups
      : filterGroupsBySearch(current.groups, search);
  const searchingIncomplete =
    !searchReleased && current.nextCursor !== null && Boolean(search.trim());
  const searchPagingError =
    current.paging === "failed" || current.paging === "offline";
  const rawFilteredSummary = countFilesSummary(t, filteredGroups);
  const filteredCount =
    current.nextCursor === null
      ? rawFilteredSummary || t("web.files.filesClient.zeroFiles")
      : searchingIncomplete
        ? rawFilteredSummary
          ? searchPagingError
            ? t("web.files.filesClient.countInLoaded", {
                summary: rawFilteredSummary,
              })
            : t("web.files.filesClient.countSearching", {
                summary: rawFilteredSummary,
              })
          : searchPagingError
            ? t("web.files.filesClient.noMatchInLoaded")
            : t("web.files.filesClient.searchingRemaining")
        : "";
  const browseNoMatchMessage = searchingIncomplete
    ? searchPagingError
      ? t("web.files.filesClient.noMatchInLoaded")
      : t("web.files.filesClient.searchingRemaining")
    : undefined;
  const [onlyGroup] = filteredGroups;
  const singleGroupSummary =
    !activeSearch && filteredGroups.length === 1 && onlyGroup
      ? countFileItems(t, onlyGroup.files) ||
        t("web.files.filesClient.zeroFiles")
      : "";
  const totalSearchMatches = fileSearch.matches.reduce(
    (sum, item) => sum + item.count,
    0,
  );
  const headerResultCount = activeSearch
    ? fileSearch.status === "loading"
      ? t("web.files.filesClient.searchSearching")
      : fileSearch.status === "ready"
        ? t("web.files.filesClient.searchCount", { count: totalSearchMatches })
        : ""
    : singleGroupSummary === filteredCount
      ? ""
      : filteredCount;
  const noMatchMessage = activeSearch
    ? fileSearch.status === "offline"
      ? t("web.files.filesClient.searchOffline")
      : fileSearch.status === "failed"
        ? t("web.files.filesClient.searchFailed")
        : fileSearch.status === "loading" && !fileSearch.hasPreviousResults
          ? t("web.files.filesClient.searchSearching")
          : undefined
    : browseNoMatchMessage;

  const pagingState = activeSearch ? fileSearch.paging : current.paging;
  const moreLabel =
    pagingState === "offline"
      ? t("web.files.filesClient.moreOffline")
      : pagingState === "failed"
        ? t("web.files.filesClient.moreFailed")
        : pagingState === "loading"
          ? t("web.files.filesClient.moreLoading")
          : t("web.files.filesClient.showMore");

  const searchRetryMore =
    activeSearch &&
    (fileSearch.status === "failed" || fileSearch.status === "offline")
      ? {
          label: t("web.files.filesClient.searchRetry"),
          show: fileSearch.retry,
        }
      : undefined;
  const cursorMore = activeSearch
    ? fileSearch.status === "ready" &&
      (fileSearch.nextCursor !== null ||
        fileSearch.paging === "failed" ||
        fileSearch.paging === "offline")
      ? {
          label: moreLabel,
          show: () => {
            void fileSearch.loadMore();
          },
        }
      : undefined
    : current.nextCursor !== null ||
        current.paging === "failed" ||
        current.paging === "offline"
      ? {
          label: moreLabel,
          show: () => {
            void onMoreFiles();
          },
        }
      : undefined;

  const mapFileRow = (file: SpaceFileSummary | FileHit) => {
    const hit = "match" in file ? file : undefined;
    const hitMeta = hit ? searchHitMeta(t, format, hit) : undefined;
    const version = hitMeta ? hitMeta.matchedVersion : file.version;
    const olderMatch = hitMeta?.olderMatch ?? false;
    const href = spaceFileHref(webBase, scene, file.id, version);
    const coverKind = file.link ? ("link" as const) : fileNameKind(file.title);
    const detail = hitMeta
      ? hitMeta.items.filter(Boolean).join(" · ")
      : [
          workState(t, file.state, true),
          ...(file.link
            ? [linkHost(file.link.address)]
            : [file.size !== undefined ? format.size(file.size) : undefined]),
          fileAttribution(t, file.added_by?.name),
          file.summary,
        ]
          .filter(Boolean)
          .join(" · ");
    const unscanned = !olderMatch && !file.link && file.scanned === false;
    return {
      id: file.id,
      title: file.title,
      description:
        version === undefined ? (
          detail
        ) : (
          <span>
            <Tag truncate={false}>
              {t("web.files.filesClient.versionTag", {
                version,
              })}
            </Tag>{" "}
            {detail}
          </span>
        ),
      cover: {
        kind: coverKind,
        image:
          !file.link && previewsAsImage(file.title)
            ? spaceFileDownloadHref(webBase, scene, file.id, version)
            : undefined,
      },
      mark: file.link
        ? spaceFileRoleLabel(t, file, t("web.files.filesClient.link"))
        : olderMatch
          ? undefined
          : unscanned
            ? t("web.files.filesClient.notScanned")
            : spaceFileRoleLabel(t, file),
      warning: unscanned,
      phone,
      selected:
        activeFileId !== undefined
          ? activeFileId === file.id
          : activeFilePath === file.id,
      onOpen: href
        ? () => {
            openFileRoute(href);
          }
        : undefined,
    };
  };

  const showLibrary = query.all || activeSearch;
  const libraryDisplay =
    query.all && libraryAvailable ? ("page" as const) : ("search" as const);
  const libraryOrders =
    activeSearch && searchRanking
      ? ([
          { value: "match", label: t("web.files.allFiles.orderMatch") },
          { value: "newest", label: t("web.files.filesClient.orderNewest") },
        ] as const)
      : ([
          { value: "newest", label: t("web.files.filesClient.orderNewest") },
        ] as const);
  const libraryOrder =
    activeSearch && searchRanking ? fileSearch.sort : "newest";

  const library = showLibrary
    ? {
        display: libraryDisplay,
        ...scene,
        webBase,
        phone,
        heading: libraryDisplay === "page",
        searchInPage: libraryDisplay === "search",
        back:
          libraryDisplay === "page"
            ? { label: t("web.files.filesClient.backFiles"), href: filesHref }
            : undefined,
        onNavigate: (href: string) => {
          router.push(href, { scroll: false });
        },
        searchable: true,
        search: searchReleased ? fileSearch.query : search,
        onSearch: searchReleased ? fileSearch.setQuery : setSearch,
        filters,
        onFilters: (next: FilterSelections) => {
          replaceQuery({
            task: next.task?.[0],
            name: next.name?.[0],
            all: libraryAvailable ? true : undefined,
          });
        },
        fields,
        presets: [["all", t("web.files.filesClient.presetAll")] as const],
        preset: "all",
        onPreset: noop,
        orders: libraryOrders,
        order: libraryOrder,
        onOrder: (next: string) => {
          if (activeSearch && searchRanking) {
            fileSearch.setSort(next as FileSearchOrder);
          }
        },
        resultCount: headerResultCount,
        noMatchMessage,
        matches: activeSearch
          ? fileSearch.matches.map(({ task_id, key, count: matchCount }) => ({
              id: task_id,
              title: key,
              count: format.number(matchCount),
            }))
          : undefined,
        onClear:
          query.task ||
          query.name ||
          (searchReleased ? fileSearch.query : search)
            ? () => {
                if (searchReleased) {
                  fileSearch.setQuery("");
                  const searchOnlyName = Boolean(
                    query.name && !query.name.includes("/"),
                  );
                  if (query.task || query.name) {
                    replaceQuery({
                      q: undefined,
                      sort: undefined,
                      task: activeSearch ? query.task : undefined,
                      name:
                        activeSearch && !searchOnlyName
                          ? query.name
                          : undefined,
                    });
                  }
                } else {
                  setSearch("");
                  if (query.task || query.name) replaceQuery({});
                }
              }
            : undefined,
        groups: filteredGroups.map(({ task, files }) => {
          const shownAll = Boolean(expanded[task.task_id]);
          const visible = shownAll ? files : files.slice(0, 5);
          return {
            id: task.task_id,
            title: `${task.key} · ${task.title}`,
            summary:
              countFileItems(t, files) || t("web.files.filesClient.zeroFiles"),
            rows: visible.map(mapFileRow),
            more:
              !shownAll && files.length > 5
                ? {
                    label: t("web.files.filesClient.showAllInTask", {
                      count: format.number(files.length),
                      key: task.key,
                    }),
                    show: () => {
                      setExpanded((prev) => ({
                        ...prev,
                        [task.task_id]: true,
                      }));
                    },
                  }
                : undefined,
          };
        }),
        more: searchRetryMore ?? cursorMore,
      }
    : undefined;

  const pinnedRecords: PinnedRecord[] = (pinAnswers.pins ?? []).map((pin) => ({
    ...pin,
    space: { id: scene.spaceId, name: space.name },
  }));

  const allItemsCount = first.items.reduce(
    (sum, group) => sum + group.files.length,
    0,
  );
  const fewFiles =
    first.next_cursor === null &&
    allItemsCount > 0 &&
    allItemsCount <= fewFilesThreshold;
  // Never show "No results yet" above files that exist (for example, links or files without a result card).
  const listInsteadOfShelf =
    !query.all && allItemsCount > 0 && (fewFiles || latestCards.length === 0);

  if (listInsteadOfShelf) {
    const showAllButton =
      !fewFiles && isReleased("space_pages", scene.navigation.released);
    const toReviewFileIds = new Set(
      first.results.flatMap((result) =>
        result.to_review ? result.files.map((file) => file.id) : [],
      ),
    );
    const rows = current.groups.flatMap(({ task, files }) => {
      return files.map((file) => {
        const href = spaceFileHref(webBase, scene, file.id, file.version);
        const coverKind = file.link
          ? ("link" as const)
          : fileNameKind(file.title);
        const unscanned = !file.link && file.scanned === false;
        const waitingReview = !file.link && toReviewFileIds.has(file.id);
        const description = [
          workState(t, file.state, true),
          task.title,
          file.added_by?.name ?? file.agent_name,
          file.link ? linkHost(file.link.address) : undefined,
        ]
          .filter(Boolean)
          .join(" · ");
        return {
          id: file.id,
          title: file.title,
          description,
          cover: {
            kind: coverKind,
            image:
              !file.link && previewsAsImage(file.title)
                ? spaceFileDownloadHref(webBase, scene, file.id, file.version)
                : undefined,
          },
          mark: file.link
            ? spaceFileRoleLabel(t, file, t("web.files.filesClient.link"))
            : unscanned
              ? t("web.files.filesClient.notScanned")
              : waitingReview
                ? t("web.files.fileView.verdictToReview")
                : spaceFileRoleLabel(t, file),
          markTone:
            !file.link && !unscanned && waitingReview
              ? ("to-review" as const)
              : undefined,
          warning: unscanned,
          selected:
            activeFileId !== undefined
              ? activeFileId === file.id
              : activeFilePath === file.id,
          onOpen: href
            ? () => {
                openFileRoute(href);
              }
            : undefined,
        };
      });
    });

    return (
      <FilesListView
        spaceId={scene.spaceId}
        count={count}
        rows={rows}
        phone={phone}
        onAllFiles={showAllButton ? openAllFiles : undefined}
        pinned={
          pinsReleased
            ? {
                records: pinnedRecords,
                failed: pinUnanswered.pins === "failed",
                onRetry: refreshPins,
              }
            : undefined
        }
      />
    );
  }

  return (
    <FilesPageView
      namespace={scene.namespace}
      spaceId={scene.spaceId}
      spaceSlug={scene.spaceSlug}
      navigation={scene.navigation}
      webBase={webBase}
      phone={phone}
      state="ready"
      onRetry={refresh}
      count={count}
      search={searchReleased ? fileSearch.query : ""}
      onSearch={searchReleased ? fileSearch.setQuery : noop}
      layout={filesLayout(pinsReleased)}
      widgetData={{
        isLead: false,
        prompt,
        pins: pinnedRecords,
        access: [],
        evidence: { goals: [], evidence: [], accessReports: [] },
      }}
      widgets={{
        latest: {
          name: widgetName(t, "latest"),
          icon: widgets.latest.icon,
          onOpen: openAllFiles,
        },
        ...(pinsReleased
          ? {
              pinned: {
                name: widgetName(t, "pinned"),
                icon: widgets.pinned.icon,
                loading: pinUnanswered.pins === "loading",
                onRetry:
                  pinUnanswered.pins === "failed" ? refreshPins : undefined,
              },
            }
          : {}),
      }}
      latest={
        emptySpace
          ? undefined
          : {
              results: latestCards,
              historicalArrivals: [],
              today,
              readerId: reader,
              onOpenResult: (result) => {
                if (result.href) openFileRoute(result.href);
              },
            }
      }
      onLibrary={openAllFiles}
      library={library}
      onClose={noop}
      onBack={() => {
        router.back();
      }}
    />
  );
}
