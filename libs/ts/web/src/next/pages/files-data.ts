import type { Translate } from "@lorebay/ui/messages";
import type { Formats } from "@lorebay/ui/format";
import { notFound } from "next/navigation";
import { z } from "zod";

import type {
  FileGroup,
  LatestResultAnswer,
  LinkAudience,
  listSpaceFiles,
  SpaceFileSummary,
} from "../../api/files";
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

const fileKindKeys: Readonly<Record<string, Parameters<Translate>[0]>> = {
  image: "web.files.filesData.kindImage",
  svg: "web.files.filesData.kindSvg",
  pdf: "web.files.filesData.kindPdf",
  markdown: "web.files.filesData.kindMarkdown",
  plain_text: "web.files.filesData.kindPlainText",
  csv: "web.files.filesData.kindCsv",
  json: "web.files.filesData.kindJson",
  document: "web.files.filesData.kindDocument",
  slides: "web.files.filesData.kindSlides",
  spreadsheet: "web.files.filesData.kindSpreadsheet",
  video: "web.files.filesData.kindVideo",
  audio: "web.files.filesData.kindAudio",
  page: "web.files.filesData.kindPage",
  archive: "web.files.filesData.kindArchive",
  code: "web.files.filesData.kindCode",
  other: "web.files.filesData.kindOther",
  link: "web.files.filesData.kindLink",
};

// TODO(#1424): remove once overview-data.ts switches to fileKindLabel.
export function spaceFileKindLabel(kind: string): string {
  return fileKindLabels[kind] ?? "Document";
}

export function fileKindLabel(t: Translate, kind: string): string {
  const key = fileKindKeys[kind];
  return t(key ?? "web.files.filesData.kindDocument");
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

export function linkAudienceText(
  t: Translate,
  format: Formats,
  audience: LinkAudience | undefined,
): string {
  if (!audience) return "";
  switch (audience.kind) {
    case "space":
      return t("web.files.filesData.audienceSpace");
    case "org":
      return t("web.files.filesData.audienceOrg");
    case "restricted":
      return t("web.files.filesData.audienceRestricted");
    case "unknown":
      return t("web.files.filesData.audienceUnknown");
    case "people":
      return format.list(audience.people, "comma");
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

/** What a latest result's card says of its review. */
export function resultState({
  review,
  to_review: toReview,
}: Pick<LatestResultAnswer, "review" | "to_review">) {
  if (toReview) return "to-review" as const;
  if (review === "accepted") return "accepted" as const;
  return review === "changes_requested"
    ? ("returned" as const)
    : ("delivered" as const);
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

export function countFileItems(
  t: Translate,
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
    parts.push(t("web.files.filesData.fileCount", { count: files }));
  }
  if (links > 0) {
    parts.push(t("web.files.filesData.linkCount", { count: links }));
  }
  return parts.join(" · ");
}

export function countFilesSummary(
  t: Translate,
  groups: readonly FileGroup[],
): string {
  return countFileItems(
    t,
    groups.flatMap((group) => group.files),
  );
}

export function spaceFileRoleLabel(
  t: Translate,
  file: Pick<SpaceFileSummary, "role" | "link">,
  linkFallback?: string,
): string | undefined {
  if (file.link) {
    return file.link.role === "evidence"
      ? t("web.files.filesData.roleEvidence")
      : file.link.role === "produced"
        ? t("web.files.filesData.roleProduced")
        : file.link.role === "used"
          ? t("web.files.filesData.roleUsed")
          : linkFallback;
  }
  return file.role === "requested"
    ? t("web.files.filesData.roleRequested")
    : file.role === "supporting"
      ? t("web.files.filesData.roleSupporting")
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
