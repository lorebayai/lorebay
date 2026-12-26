"use client";

import { useLocale, useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { FileListRow } from "@lorebay/ui/file-list-row";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import type { LatestResult } from "@lorebay/ui/latest-results";
import { PageHeader } from "@lorebay/ui/page-header";
import { Pinned, type PinnedRecord } from "@lorebay/ui/pinned";
import { Tag } from "@lorebay/ui/tag";
import { formats, matchesFoldedText, useFormats } from "@lorebay/ui/format";
import {
  Archive,
  AudioLines,
  ChevronRight,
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
import { workState } from "../../views/spaces/files/file-view/work-state";
import { filesTitle } from "../../views/spaces/files/files-page/files-loading";
import { FilesPageView } from "../../views/spaces/files/files-page/files-page-view";
import { fileNameKind } from "../../views/spaces/tasks/task-page/files-model";
import { FrameOfflineNotice } from "../../shell/frame-offline-notice";
import { widgetName, widgets } from "../../widgets";
import {
  countFileItems,
  countFilesSummary,
  duplicateStoredFileNames,
  fileBasename,
  fileKindLabel,
  filesSearchParams,
  resultState,
  spaceActor,
  spaceFileDownloadHref,
  spaceFileHref,
  spaceFileTargetPath,
  spaceFilesHref,
  spaceFileRoleLabel,
  type FilesAnswer,
  type FilesQuery,
} from "./files-data";
import { useSpacePanelKept } from "../layouts/space-panel";
import FilesLoading from "./files-loading";
import type { readFiles } from "./files-read";
import { canActInSpace, type TaskSpaceAccess } from "./task-projection";
import { useFreshRead } from "./use-fresh-read";
import { usePhone } from "./use-phone";
import { useSources } from "./use-sources";
import type { OverviewAnswers } from "./overview-data";
import css from "./files-client.module.css";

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

function mergeGroups(
  existing: readonly FileGroup[],
  incoming: readonly FileGroup[],
): FileGroup[] {
  const byTaskId = new Map<
    string,
    { task: FileGroup["task"]; files: SpaceFileSummary[]; ids: Set<string> }
  >();
  const ordered: {
    task: FileGroup["task"];
    files: SpaceFileSummary[];
    ids: Set<string>;
  }[] = [];
  const ingest = (group: FileGroup) => {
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
  space: { name: string; role: TaskSpaceAccess["role"] };
  query: FilesQuery;
  readAt: number;
  timeZone: string;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const router = useRouter();
  const refresh = useAppRefresh();
  const pinsReleased = isReleased("pins", scene.navigation.released);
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
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/files`);
  url.search = new URLSearchParams({
    namespace: scene.navigation.namespaceId ?? scene.namespace,
    space: scene.spaceId,
    ...(query.task && { task: query.task }),
    ...(query.name && { name: query.name }),
    ...(!query.all && { latest: "1" }),
  }).toString();
  const first = useFreshRead(url.href, readAt, async (signal) => {
    const response = await fetch(url, { signal, cache: "no-store" });
    if (!response.ok) throw new Error("Couldn’t load files.");
    return (await response.json()) as Awaited<ReturnType<typeof readFiles>>;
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
      query.all &&
      search.trim() &&
      current &&
      current.nextCursor !== null &&
      !current.paging
    ) {
      autoSearchDrain();
    }
  }, [query.all, search, current]);
  if (first === undefined) return <FilesLoading />;
  if (!first || !current)
    return <AddressStateView state="error" phone={phone} onRetry={refresh} />;
  const filesHref = spaceFilesHref(webBase, scene) ?? "";
  const spaceHref = sceneRouteHref(webBase, scene, "space");

  function openAllFiles() {
    if (!filesHref) return;
    const url = new URL(filesHref);
    url.search = filesSearchParams({ all: true }).toString();
    router.push(url.href, { scroll: false });
  }

  function replaceQuery(next: { task?: string; name?: string }) {
    if (!filesHref) return;
    const url = new URL(filesHref);
    url.search = filesSearchParams({
      all: true,
      task: next.task,
      name: next.name,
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
          groups: mergeGroups(value.groups, page.items),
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
      chosen && spaceFileHref(webBase, scene, chosen.key, chosen.version);
    if (!chosen || !href) return [];
    const minutes = Math.max(
      0,
      Math.floor((current.now - Date.parse(result.delivered_at)) / 60_000),
    );
    const actor = spaceActor(result.agent.name);
    const kindLabel = fileKindLabel(t, chosen.kind);
    const facts = chosen.size !== undefined ? format.size(chosen.size) : "";
    const isImage =
      chosen.kind === "image" || fileNameKind(chosen.title) === "image";
    return [
      {
        id: chosen.id,
        taskKey: task.key,
        title: task.title,
        href,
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

  const titleCounts = new Map<string, number>();
  for (const { task } of current.groups) {
    titleCounts.set(task.title, (titleCounts.get(task.title) ?? 0) + 1);
  }
  const taskLabel = (task: FileGroup["task"]) =>
    (titleCounts.get(task.title) ?? 0) > 1
      ? `${task.title} (${task.key})`
      : task.title;

  const selectedTask = query.task
    ? current.groups.find(
        ({ task }) => task.key === query.task || task.task_id === query.task,
      )?.task
    : undefined;
  const taskOptions = query.task
    ? [
        {
          value: query.task,
          label: selectedTask ? taskLabel(selectedTask) : query.task,
        },
      ]
    : current.groups.map(({ task }) => ({
        value: task.key,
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
    ...(query.task ? { task: [query.task] } : {}),
    ...(query.name ? { name: [query.name] } : {}),
  };

  const count =
    current.nextCursor === null ? countFilesSummary(t, current.groups) : "";
  const filteredGroups = filterGroupsBySearch(current.groups, search);
  const searchingIncomplete =
    current.nextCursor !== null && Boolean(search.trim());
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
  const noMatchMessage = searchingIncomplete
    ? searchPagingError
      ? t("web.files.filesClient.noMatchInLoaded")
      : t("web.files.filesClient.searchingRemaining")
    : undefined;
  const [onlyGroup] = filteredGroups;
  const singleGroupSummary =
    filteredGroups.length === 1 && onlyGroup
      ? countFileItems(t, onlyGroup.files) ||
        t("web.files.filesClient.zeroFiles")
      : "";
  const headerResultCount =
    singleGroupSummary === filteredCount ? "" : filteredCount;

  const moreLabel =
    current.paging === "offline"
      ? t("web.files.filesClient.moreOffline")
      : current.paging === "failed"
        ? t("web.files.filesClient.moreFailed")
        : current.paging === "loading"
          ? t("web.files.filesClient.moreLoading")
          : t("web.files.filesClient.showMore");

  const library = query.all
    ? {
        display: "page" as const,
        ...scene,
        webBase,
        phone,
        heading: true,
        back: { label: t("web.files.filesClient.backFiles"), href: filesHref },
        onNavigate: (href: string) => {
          router.push(href, { scroll: false });
        },
        searchable: true,
        search,
        onSearch: setSearch,
        filters,
        onFilters: (next: FilterSelections) => {
          replaceQuery({ task: next.task?.[0], name: next.name?.[0] });
        },
        fields,
        presets: [["all", t("web.files.filesClient.presetAll")] as const],
        preset: "all",
        onPreset: noop,
        orders: [
          {
            value: "newest",
            label: t("web.files.filesClient.orderNewest"),
          },
        ] as const,
        order: "newest",
        onOrder: noop,
        resultCount: headerResultCount,
        noMatchMessage,
        onClear:
          query.task || query.name || search
            ? () => {
                setSearch("");
                if (query.task || query.name) replaceQuery({});
              }
            : undefined,
        groups: filteredGroups.map(({ task, files }) => {
          const shownAll = Boolean(expanded[task.task_id]);
          const visible = shownAll ? files : files.slice(0, 5);
          const duplicateNames = duplicateStoredFileNames(
            current.groups.find((group) => group.task.task_id === task.task_id)
              ?.files ?? files,
          );
          return {
            id: task.task_id,
            title: `${task.key} · ${task.title}`,
            summary:
              countFileItems(t, files) || t("web.files.filesClient.zeroFiles"),
            rows: visible.map((file) => {
              const targetPath = spaceFileTargetPath(file, duplicateNames);
              const href = spaceFileHref(
                webBase,
                scene,
                targetPath,
                file.version,
              );
              const coverKind = file.link
                ? ("link" as const)
                : fileNameKind(file.title);
              const work = workState(t, file.state, true);
              const detail = [
                work,
                ...(file.link
                  ? [linkHost(file.link.address)]
                  : [
                      file.size !== undefined
                        ? format.size(file.size)
                        : undefined,
                    ]),
                file.summary,
              ]
                .filter(Boolean)
                .join(" · ");
              const unscanned = !file.link && file.scanned === false;
              return {
                id: file.id,
                title: file.title,
                description:
                  file.version === undefined ? (
                    detail
                  ) : (
                    <span>
                      <Tag truncate={false}>
                        {t("web.files.filesClient.versionTag", {
                          version: file.version,
                        })}
                      </Tag>{" "}
                      {detail}
                    </span>
                  ),
                cover: {
                  kind: coverKind,
                  image:
                    !file.link &&
                    (file.kind === "image" || coverKind === "image")
                      ? spaceFileDownloadHref(
                          webBase,
                          scene,
                          file.id,
                          file.version,
                        )
                      : undefined,
                },
                mark: file.link
                  ? spaceFileRoleLabel(t, file, t("web.files.filesClient.link"))
                  : unscanned
                    ? t("web.files.filesClient.notScanned")
                    : spaceFileRoleLabel(t, file),
                warning: unscanned,
                phone,
                selected:
                  activeFileId !== undefined
                    ? activeFileId === file.id
                    : activeFilePath !== undefined &&
                      activeFilePath === targetPath,
                onOpen: href
                  ? () => {
                      openFileRoute(href);
                    }
                  : undefined,
              };
            }),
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
        more:
          current.nextCursor !== null ||
          current.paging === "failed" ||
          current.paging === "offline"
            ? {
                label: moreLabel,
                show: () => {
                  void onMoreFiles();
                },
              }
            : undefined,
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
    !query.all &&
    !query.task &&
    !query.name &&
    first.next_cursor === null &&
    allItemsCount > 0 &&
    allItemsCount <= fewFilesThreshold;
  // Never show "No results yet" above files that exist (for example, links or files without a result card).
  const listInsteadOfShelf =
    !query.all && allItemsCount > 0 && (fewFiles || latestCards.length === 0);

  if (listInsteadOfShelf) {
    const showAllButton =
      !fewFiles || first.next_cursor !== null || query.task || query.name;
    const rows = current.groups.flatMap(({ task, files }) => {
      const duplicateNames = duplicateStoredFileNames(files);
      return files.map((file) => {
        const targetPath = spaceFileTargetPath(file, duplicateNames);
        const href = spaceFileHref(webBase, scene, targetPath, file.version);
        const coverKind = file.link
          ? ("link" as const)
          : fileNameKind(file.title);
        const unscanned = !file.link && file.scanned === false;
        const description = [
          task.title,
          file.agent_name,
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
              !file.link && (file.kind === "image" || coverKind === "image")
                ? spaceFileDownloadHref(webBase, scene, file.id, file.version)
                : undefined,
          },
          mark: file.link
            ? spaceFileRoleLabel(t, file, t("web.files.filesClient.link"))
            : unscanned
              ? t("web.files.filesClient.notScanned")
              : spaceFileRoleLabel(t, file),
          warning: unscanned,
          phone,
          selected:
            activeFileId !== undefined
              ? activeFileId === file.id
              : activeFilePath !== undefined && activeFilePath === targetPath,
          onOpen: href
            ? () => {
                openFileRoute(href);
              }
            : undefined,
        };
      });
    });

    return (
      <div className={css.page}>
        <PageHeader
          className={css.header}
          title={filesTitle(t)}
          description={count}
          actions={
            showAllButton ? (
              <Button
                variant="ghost"
                size="page-action"
                trailingIcon={ChevronRight}
                onClick={openAllFiles}
              >
                {t("web.files.filesPage.allFiles")}
              </Button>
            ) : undefined
          }
        />
        <FrameOfflineNotice />
        <ul className={css.rows} aria-label={filesTitle(t)}>
          {rows.map((row) => (
            <FileListRow key={row.id} {...row} />
          ))}
        </ul>
        {pinsReleased &&
          (pinnedRecords.length > 0 || pinUnanswered.pins === "loading") && (
            <Pinned
              headingLevel={2}
              size={phone ? "phone" : "M"}
              state={
                pinUnanswered.pins === "failed"
                  ? { kind: "failed", onRetry: refreshPins }
                  : pinUnanswered.pins === "loading"
                    ? { kind: "loading" }
                    : undefined
              }
              context={{ page: "space", spaceId: scene.spaceId, view: "files" }}
              pins={pinnedRecords}
            />
          )}
      </div>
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
      search=""
      onSearch={noop}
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
                openFileRoute(result.href);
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
