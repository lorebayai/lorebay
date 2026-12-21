import { notFound } from "next/navigation";
import { z } from "zod";

import type {
  FileGroup,
  LinkAudience,
  listSpaceFiles,
  SpaceFileSummary,
} from "../../api/files";
import type { TaskDetail, TaskSummary } from "../../api/tasks";
import { matchRoute, routePath } from "../../routes";
import type { FileActor } from "../../views/spaces/files/file-view/file-record";
import {
  allowedRouteHref,
  basedRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";

const actorTones = ["tint-1", "tint-2", "tint-3"] as const;

export type FilesSearch = Record<string, string | string[] | undefined>;
export type FilesAnswer = z.output<typeof listSpaceFiles.answer>;

export interface FilesQuery {
  readonly all: boolean;
  readonly task?: string;
  readonly name?: string;
}

function singleSearchParam(
  value: string | string[] | undefined,
): string | undefined {
  if (Array.isArray(value)) notFound();
  return value;
}

export function parseFilesQuery(search: FilesSearch): FilesQuery {
  const view = singleSearchParam(search.view);
  const rawTask = singleSearchParam(search.task);
  const rawName = singleSearchParam(search.name);
  if (view !== undefined && view !== "all") notFound();
  const task = rawTask ? rawTask : undefined;
  const name = rawName ? rawName : undefined;
  return {
    all: view === "all" || task !== undefined || name !== undefined,
    task,
    name,
  };
}

export function filesSearchParams(query: {
  all?: boolean;
  task?: string;
  name?: string;
}): URLSearchParams {
  const params = new URLSearchParams();
  if (query.all) params.set("view", "all");
  if (query.task) params.set("task", query.task);
  if (query.name) params.set("name", query.name);
  return params;
}

const fileKindLabels: Readonly<Record<string, string>> = {
  image: "Image",
  svg: "SVG",
  pdf: "PDF",
  markdown: "Markdown",
  plain_text: "Plain text",
  csv: "CSV",
  json: "JSON",
  document: "Document",
  slides: "Slides",
  spreadsheet: "Spreadsheet",
  video: "Video",
  audio: "Audio",
  page: "Page",
  archive: "Archive",
  code: "Code",
  other: "Other",
  link: "Link",
};

export function spaceFileKindLabel(kind: string): string {
  return fileKindLabels[kind] ?? "Document";
}

export function spaceActor(name: string): FileActor & {
  letter: string;
  tone: "tint-1" | "tint-2" | "tint-3";
} {
  let hash = 0;
  for (const ch of name) hash = (hash * 31 + (ch.codePointAt(0) ?? 0)) | 0;
  const zeroBased = Math.abs(hash) % 3;
  const tint = (zeroBased + 1) as 1 | 2 | 3;
  return {
    name,
    agent: true,
    letter: Array.from(name)[0] ?? "",
    tint,
    tone: actorTones[zeroBased] ?? "tint-1",
  };
}

export function spaceFilesHref(
  base: string,
  scene: Pick<
    SceneNavigation,
    "namespace" | "spaceId" | "spaceSlug" | "navigation"
  >,
): string | undefined {
  return allowedRouteHref(
    base,
    scene.navigation,
    basedRouteHref(base, "files", {
      namespace: scene.namespace,
      space: scene.spaceSlug,
    }),
    "files",
    { spaceId: scene.spaceId },
  );
}

export function spaceFileHref(
  base: string,
  scene: Pick<
    SceneNavigation,
    "namespace" | "spaceId" | "spaceSlug" | "navigation"
  >,
  path: string,
  version?: number,
): string | undefined {
  const href = basedRouteHref(base, "file", {
    namespace: scene.namespace,
    space: scene.spaceSlug,
    path,
  });
  if (!href) return undefined;
  return allowedRouteHref(
    base,
    scene.navigation,
    fileVersionHref(href, version),
    "file",
    { spaceId: scene.spaceId },
  );
}

export function fileVersionHref(href: string, version?: number): string {
  return version === undefined ? href : `${href}?v=${String(version)}`;
}

export function calendarDayInZone(iso: string, timeZone: string): string {
  return new Intl.DateTimeFormat("en-CA", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
    timeZone,
  }).format(new Date(iso));
}

export function linkAudienceText(audience: LinkAudience | undefined): string {
  if (!audience) return "";
  switch (audience.kind) {
    case "space":
      return "Space members";
    case "org":
      return "Anyone in the organization";
    case "restricted":
      return "Restricted";
    case "unknown":
      return "Access unknown";
    case "people":
      return audience.people.join(", ");
  }
}

export function spaceFileDownloadHref(
  base: string,
  scene: Pick<SceneNavigation, "namespace" | "spaceSlug">,
  fileId: string,
  version?: number,
): string {
  const params = new URLSearchParams({
    namespace: scene.namespace,
    space: scene.spaceSlug,
  });
  if (version !== undefined) params.set("v", String(version));
  return `${base.replace(/\/+$/u, "")}/web/downloads/${encodeURIComponent(fileId)}?${params.toString()}`;
}

export const latestResultsMaxSlots = 5;

export interface TaskDelivery {
  readonly review:
    "to-review" | "delivered" | "accepted" | "returned" | "declined";
  readonly deliveredAt: string;
  readonly waitsOnId?: string;
}

export function deliveryTimeMs(
  delivery: Pick<TaskDelivery, "deliveredAt">,
): number {
  const ms = Date.parse(delivery.deliveredAt);
  return Number.isFinite(ms) ? ms : 0;
}

export function taskDeliveryFromRecord(
  task: Pick<
    TaskSummary,
    "state" | "group" | "review" | "review_request" | "state_changed_at"
  > & { readonly ended_at?: string | null },
): TaskDelivery | undefined {
  const deliveredAt = task.ended_at ?? task.state_changed_at;
  if (task.group === "to_review") {
    return {
      review: "to-review",
      deliveredAt: task.state_changed_at,
      waitsOnId: task.review_request?.waits_on?.id ?? undefined,
    };
  }
  if (task.review === "accepted") {
    return { review: "accepted", deliveredAt };
  }
  if (task.review === "changes_requested") {
    return { review: "returned", deliveredAt: task.state_changed_at };
  }
  if (task.review === "declined") {
    return { review: "declined", deliveredAt: task.state_changed_at };
  }
  if (task.state === "done") {
    return { review: "delivered", deliveredAt };
  }
  return undefined;
}

export function duplicateStoredFileNames(
  files: readonly { readonly name: string; readonly link?: unknown }[],
): Set<string> {
  const counts = new Map<string, number>();
  for (const file of files) {
    if (file.link) continue;
    counts.set(file.name, (counts.get(file.name) ?? 0) + 1);
  }
  const duplicates = new Set<string>();
  for (const [name, count] of counts) {
    if (count > 1) duplicates.add(name);
  }
  return duplicates;
}

const fileKeyPattern = /^F-[1-9][0-9]*$/iu;
const probeOrigin = "https://lorebay.example.com";

export function isFileKeyOrId(path: string): boolean {
  return fileKeyPattern.test(path) || z.uuid().safeParse(path).success;
}

export function canRoundTripFilePath(name: string): boolean {
  if (!name || isFileKeyOrId(name)) return false;
  const parts = name.split("/");
  if (parts.some((part) => !part || part === "." || part === "..")) {
    return false;
  }
  try {
    // Browser URL normalization collapses dot segments before FileRoute sees the path.
    const path = routePath("file", {
      namespace: "namespace",
      space: "space",
      path: name,
    });
    const normalized = URL.parse(path, probeOrigin);
    if (!normalized || normalized.origin !== probeOrigin) return false;
    const matched = matchRoute(normalized.pathname);
    return matched?.id === "file" && matched.params.path === name;
  } catch {
    return false;
  }
}

export function spaceFileTargetPath(
  file: {
    readonly key: string;
    readonly name: string;
    readonly link?: unknown;
  },
  duplicates: ReadonlySet<string>,
): string {
  return file.link ||
    duplicates.has(file.name) ||
    !canRoundTripFilePath(file.name)
    ? file.key
    : file.name;
}

export type LatestDelivery = TaskDelivery & {
  task: FileGroup["task"];
  file: Pick<
    SpaceFileSummary,
    "id" | "key" | "title" | "size" | "agent_name"
  > & {
    kind: string;
    version: number;
  };
};

export function latestDelivery(task: TaskDetail): LatestDelivery | undefined {
  const saved = task.results?.items.find(({ version }) => version > 0);
  if (!saved) return;
  const delivery =
    taskDeliveryFromRecord(task) ??
    ({
      review: "delivered",
      deliveredAt: saved.created_at,
    } as const);
  const file = saved.result.deliverables.find(
    (item) =>
      "id" in item &&
      item.role === "requested" &&
      !item.link &&
      item.version !== undefined,
  );
  if (!file || !("id" in file) || file.version === undefined) return;
  const { id, key, title, size, kind, agent_name, version } = file;
  return {
    ...delivery,
    task: { task_id: task.task_id, key: task.key, title: task.title },
    file: { id, key, title, size, kind, agent_name, version },
  };
}

export function countFileItems(
  items: readonly { readonly link?: unknown }[],
): string {
  let files = 0;
  let links = 0;
  for (const item of items) {
    if (item.link) links += 1;
    else files += 1;
  }
  const parts: string[] = [];
  if (files > 0) {
    parts.push(`${String(files)} ${files === 1 ? "file" : "files"}`);
  }
  if (links > 0) {
    parts.push(`${String(links)} ${links === 1 ? "link" : "links"}`);
  }
  return parts.join(" · ");
}

export function countFilesSummary(groups: readonly FileGroup[]): string {
  return countFileItems(groups.flatMap((group) => group.files));
}

export function spaceFileRoleLabel(
  file: Pick<SpaceFileSummary, "role" | "link">,
  linkFallback?: string,
): string | undefined {
  if (file.link) {
    return file.link.role === "evidence"
      ? "Evidence"
      : file.link.role === "produced"
        ? "Produced"
        : file.link.role === "used"
          ? "Used"
          : linkFallback;
  }
  return file.role === "requested"
    ? "Requested"
    : file.role === "supporting"
      ? "Supporting"
      : undefined;
}

export function isSameSpacePanelHref(
  base: string,
  scene: Pick<SceneNavigation, "namespace" | "spaceSlug">,
  href: string,
): boolean {
  const baseUrl = URL.parse(base, probeOrigin);
  const target = URL.parse(href, baseUrl ?? probeOrigin);
  if (!target || (baseUrl && target.origin !== baseUrl.origin)) return false;
  const prefix = baseUrl ? baseUrl.pathname.replace(/\/+$/u, "") : "";
  if (prefix && !target.pathname.startsWith(prefix + "/")) return false;
  const matched = matchRoute(target.pathname.slice(prefix.length) || "/");
  return (
    (matched?.id === "task" || matched?.id === "file") &&
    matched.params.namespace === scene.namespace &&
    matched.params.space === scene.spaceSlug
  );
}

export function fileBasename(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash >= 0 ? path.slice(slash + 1) : path;
}
