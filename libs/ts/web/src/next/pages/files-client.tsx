"use client";

import { useLocale, useTranslations } from "#translator";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import type { LatestResult } from "@lorebay/ui/latest-results";
import { Tag } from "@lorebay/ui/tag";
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
  type SpaceFileSummary,
} from "../../api/files";
import {
  sceneRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { useAppRefresh } from "../../shell/navigation";
import type { SpaceLayout } from "../../views/spaces/spaces/space-layout-editor";
import { workState } from "../../views/spaces/files/file-view/work-state";
import { FilesPageView } from "../../views/spaces/files/files-page/files-page-view";
import { ageText } from "../../views/spaces/requests/request";
import {
  fileNameKind,
  sizeText,
} from "../../views/spaces/tasks/task-page/files-model";
import { widgets } from "../../widgets";
import {
  calendarDayInZone,
  countFileItems,
  countFilesSummary,
  deliveryTimeMs,
  duplicateStoredFileNames,
  fileBasename,
  filesSearchParams,
  spaceActor,
  spaceFileDownloadHref,
  spaceFileHref,
  spaceFileTargetPath,
  spaceFilesHref,
  spaceFileKindLabel,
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

const noop = () => {};
const allPresets = [["all", "All"]] as const;
const allOrders = [{ value: "newest", label: "Newest" }] as const;
const layout: SpaceLayout = {
  items: [{ id: "latest", kind: "latest", size: "L" }],
};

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
  const needle = search.trim().toLowerCase();
  if (!needle) return groups;
  return groups.flatMap((group) => {
    const taskMatches =
      group.task.title.toLowerCase().includes(needle) ||
      group.task.key.toLowerCase().includes(needle);
    const matchingFiles = taskMatches
      ? group.files
      : group.files.filter(
          (file) =>
            file.title.toLowerCase().includes(needle) ||
            file.name.toLowerCase().includes(needle) ||
            (file.summary?.toLowerCase().includes(needle) ?? false) ||
            (file.link?.address.toLowerCase().includes(needle) ?? false),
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
  const router = useRouter();
  const refresh = useAppRefresh();
  const { panelOpen } = useSpacePanelKept();
  const openFileRoute = (href: string) => {
    if (panelOpen) router.replace(href, { scroll: false });
    else router.push(href, { scroll: false });
  };
  const phone = usePhone();
  const url = new URL(`${webBase.replace(/\/+$/u, "")}/web/files`);
  url.search = new URLSearchParams({
    namespace: scene.namespace,
    space: scene.spaceSlug,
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

  const latestCards: LatestResult[] = first.deliveries
    .flatMap((delivery) => {
      const { task, file: chosen } = delivery;
      const href = spaceFileHref(webBase, scene, chosen.key, chosen.version);
      if (!href) return [];
      const deliveredMs = deliveryTimeMs(delivery);
      const minutes = Math.max(
        0,
        Math.floor((current.now - deliveredMs) / 60_000),
      );
      const actor = spaceActor(chosen.agent_name);
      const kindLabel = spaceFileKindLabel(chosen.kind);
      const facts =
        chosen.size !== undefined ? sizeText(locale, chosen.size) : "";
      const isImage =
        chosen.kind === "image" || fileNameKind(chosen.title) === "image";
      return [
        {
          deliveredMs,
          card: {
            id: chosen.id,
            taskKey: task.key,
            title: task.title,
            href,
            space: { id: scene.spaceId, name: space.name },
            goal: "",
            agent: {
              name: actor.name,
              letter: actor.letter,
              tone: actor.tone,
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
            review: delivery.review,
            waitsOnId: delivery.waitsOnId,
            age: ageText(t, minutes),
            ageMinutes: minutes,
            deliveredOn: calendarDayInZone(delivery.deliveredAt, timeZone),
          },
        },
      ];
    })
    .sort(
      (a, b) =>
        a.card.ageMinutes - b.card.ageMinutes || b.deliveredMs - a.deliveredMs,
    )
    .map(({ card }) => card);

  const emptySpace =
    first.items.length === 0 &&
    latestCards.length === 0 &&
    !query.task &&
    !query.name;
  const prompt =
    canActInSpace(space) && spaceHref
      ? `Add a file to a task in ${space.name}: ${spaceHref}`
      : undefined;
  const today = calendarDayInZone(
    new Date(current.now).toISOString(),
    timeZone,
  );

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
      ? [{ id: "task", label: "Task", single: true, options: taskOptions }]
      : []),
    ...(query.name
      ? [
          {
            id: "name",
            label: "File",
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
    current.nextCursor === null ? countFilesSummary(current.groups) : "";
  const filteredGroups = filterGroupsBySearch(current.groups, search);
  const searchingIncomplete =
    current.nextCursor !== null && Boolean(search.trim());
  const searchPagingError =
    current.paging === "failed" || current.paging === "offline";
  const rawFilteredSummary = countFilesSummary(filteredGroups);
  const filteredCount =
    current.nextCursor === null
      ? rawFilteredSummary || "0 files"
      : searchingIncomplete
        ? rawFilteredSummary
          ? `${rawFilteredSummary} (${searchPagingError ? "in loaded files" : "searching more…"})`
          : searchPagingError
            ? "No match in loaded files"
            : "Searching remaining files…"
        : "";
  const noMatchMessage = searchingIncomplete
    ? searchPagingError
      ? "No match in loaded files"
      : "Searching remaining files…"
    : undefined;
  const [onlyGroup] = filteredGroups;
  const singleGroupSummary =
    filteredGroups.length === 1 && onlyGroup
      ? countFileItems(onlyGroup.files) || "0 files"
      : "";
  const headerResultCount =
    singleGroupSummary === filteredCount ? "" : filteredCount;

  const moreLabel =
    current.paging === "offline"
      ? "You’re offline. Try again"
      : current.paging === "failed"
        ? "Couldn’t load more files. Try again"
        : current.paging === "loading"
          ? "Loading…"
          : "Show more files";

  const library = query.all
    ? {
        display: "page" as const,
        ...scene,
        webBase,
        phone,
        heading: true,
        back: { label: "Files", href: filesHref },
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
        presets: allPresets,
        preset: "all",
        onPreset: noop,
        orders: allOrders,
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
            summary: countFileItems(files) || "0 files",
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
              const work = workState(file.state);
              const detail = [
                work && `W${work.slice(1)}`,
                ...(file.link
                  ? [linkHost(file.link.address)]
                  : [
                      file.size !== undefined
                        ? sizeText(locale, file.size)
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
                      <Tag truncate={false}>{`v${String(file.version)}`}</Tag>{" "}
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
                  ? spaceFileRoleLabel(file, "Link")
                  : unscanned
                    ? "Not scanned for secrets"
                    : spaceFileRoleLabel(file),
                warning: unscanned,
                phone,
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
                    label: `Show all ${String(files.length)} in ${task.key}`,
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
      layout={layout}
      widgetData={{
        isLead: false,
        prompt,
        pins: [],
        access: [],
        evidence: { goals: [], evidence: [], accessReports: [] },
      }}
      widgets={{
        latest: {
          name: widgets.latest.name,
          icon: widgets.latest.icon,
          onOpen: openAllFiles,
        },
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
