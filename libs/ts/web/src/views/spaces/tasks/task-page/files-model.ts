import type { FileStatusTone } from "@lorebay/ui/file-list-row";
import type { Translate } from "@lorebay/ui/messages";
import type {
  FileKind,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import type { Doc } from "@lorebay/ui/result-reader";
import {
  allowedDownloadHref,
  allowedFileContentHref,
  allowedRouteHref,
  allowedSourceHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import { fileAttribution } from "../../files/file-attribution";

type FileGroup = "review" | "support" | "links";
type FileMark = "Checked" | "Returned" | "Accepted";
const fileMarkTones: Readonly<Record<FileMark, FileStatusTone>> = {
  Checked: "checked",
  Returned: "returned",
  Accepted: "accepted",
};

export function fileMarkTone(
  mark: FileMark | undefined,
): FileStatusTone | undefined {
  return mark && fileMarkTones[mark];
}

export function fileMarkLabel(t: Translate, mark: FileMark): string {
  return t("web.tasks.taskPage.fileMark", { mark });
}

export type FileRecord = {
  id: string;
  spaceId: string;
  taskId: string;
  title: string;
  filename?: string;
  href?: string;
  kind: FileKind;
  group: FileGroup;
  /** Bytes. */
  size?: number;
  version?: number;
  newerCopy?: { number: number; href: string };
  versionOne?: string;
  summary: string;
  addedBy?: string;
  place?: string;
  mark?: FileMark;
  hiddenRun?: { label: string; words: string };
  /** Count from file detail; undefined means unavailable, not zero. */
  hiddenRuns?: number;
  /** True when the server could not supply hidden_runs for this file version. */
  hiddenRunsUnavailable?: boolean;
  host?: string;
  sourceMark?: string;
  url?: string;
  /** A link recorded as following its source's latest version. */
  live?: boolean;
  /** Formatted broken-link report notice for a link nobody can open. */
  cantOpenNotice?: string;
  preview?: "none" | "scanning";
  draft?: boolean;
  document?: Doc;
  asset?: { url: string; thumbnail?: string; alt?: string };
  thumbnail?: string;
  thumbnailPreview?: FileThumbnailPreview;
  download?: { url: string } | { text: string; type?: string };
  extracted?: boolean;
  tombstone?: string;
};

const fileRoutes = ["file", "file_link", "goal_check_file"] as const;

export function taskSourceHref(
  { navigation, webBase = "", spaceId }: SceneNavigation,
  href: string | undefined,
) {
  return allowedSourceHref(webBase, navigation, href, fileRoutes, { spaceId });
}

export function taskDownloadHref(
  scope: SceneNavigation,
  href: string | undefined,
) {
  return (
    allowedFileContentHref(
      scope.webBase ?? "",
      scope.navigation,
      href,
      scope,
    ) ?? taskSourceHref(scope, href)
  );
}

export function projectTaskFile(
  file: FileRecord,
  scope: SceneNavigation & { taskId: string },
): FileRecord | undefined {
  const { spaceId, taskId, navigation, webBase = "" } = scope;
  if (!file.id || file.spaceId !== spaceId || file.taskId !== taskId) return;
  const source = (href?: string) => taskSourceHref(scope, href);
  const newer = allowedRouteHref(
    webBase,
    navigation,
    file.newerCopy?.href,
    fileRoutes,
    { spaceId },
  );
  const assetUrl = source(file.asset?.url);
  const downloadUrl =
    file.download && "url" in file.download
      ? taskDownloadHref(scope, file.download.url)
      : undefined;
  return {
    ...file,
    href: allowedRouteHref(webBase, navigation, file.href, fileRoutes, {
      spaceId,
    }),
    url: source(file.url),
    newerCopy:
      newer && file.newerCopy ? { ...file.newerCopy, href: newer } : undefined,
    asset:
      file.asset && assetUrl && isReleased("rich_previews", navigation.released)
        ? {
            ...file.asset,
            url: assetUrl,
            thumbnail: source(file.asset.thumbnail),
          }
        : undefined,
    thumbnail:
      allowedFileContentHref(webBase, navigation, file.thumbnail, scope) ??
      allowedDownloadHref(webBase, file.thumbnail) ??
      (file.thumbnail?.startsWith("/") &&
      !file.thumbnail.startsWith("//") &&
      !file.thumbnail.includes("\\")
        ? file.thumbnail
        : source(file.thumbnail)),
    download:
      file.download && "text" in file.download
        ? file.download
        : downloadUrl
          ? { url: downloadUrl }
          : undefined,
  };
}

export function fileWarning(t: Translate, file: FileRecord) {
  if (file.hiddenRun) return file.hiddenRun.label;
  if (file.hiddenRuns !== undefined && file.hiddenRuns > 0)
    return t("web.tasks.taskReview.hiddenTextSentence", {
      count: 1,
    });
  if (
    file.extracted === false ||
    (file.extracted === undefined &&
      ["image", "video", "archive"].includes(file.kind))
  )
    return t("web.tasks.taskPage.notScannedForSecrets");
  return undefined;
}

export function fileSummary(t: Translate, file: FileRecord) {
  return fileAttribution(t, file.addedBy) ?? file.summary;
}

export function atVersion(file: FileRecord, version: number): FileRecord {
  if (!file.versionOne || version !== 1) return file;
  return {
    ...file,
    version,
    summary: file.versionOne,
    place: file.id === "faq" ? "a4" : undefined,
  };
}

export function versionText(t: Translate, file: FileRecord) {
  if (file.draft) return t("web.tasks.fileVersion.draft");
  if (file.kind === "link")
    return file.live ? t("web.tasks.fileVersion.liveLink") : undefined;
  return file.version === undefined
    ? undefined
    : t("web.tasks.fileVersion.numbered", { version: String(file.version) });
}

const extensionKinds: Readonly<Record<string, FileKind>> = {
  pdf: "pdf",
  csv: "sheet",
  ods: "sheet",
  tsv: "sheet",
  xls: "sheet",
  xlsx: "sheet",
  key: "deck",
  odp: "deck",
  ppt: "deck",
  pptx: "deck",
  avif: "image",
  gif: "image",
  jpeg: "image",
  jpg: "image",
  png: "image",
  svg: "image",
  webp: "image",
  mov: "video",
  mp4: "video",
  webm: "video",
  "7z": "archive",
  gz: "archive",
  tar: "archive",
  tgz: "archive",
  zip: "archive",
  eml: "email",
  msg: "email",
};

/** The cover kind a file's name gives. */
export function fileNameKind(name: string): FileKind {
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return "document";
  const extension = name.slice(dot + 1).toLowerCase();
  return Object.hasOwn(extensionKinds, extension)
    ? (extensionKinds[extension] ?? "document")
    : "document";
}

// The download route sends only these as images; any other image would show broken.
export function previewsAsImage(name: string): boolean {
  return /\.(gif|jpe?g|png|webp)$/i.test(name);
}

const kindNames = {
  document: "web.tasks.fileKind.document",
  email: "web.tasks.fileKind.email",
  sheet: "web.tasks.fileKind.sheet",
  link: "web.tasks.fileKind.link",
  deck: "web.tasks.fileKind.deck",
  image: "web.tasks.fileKind.image",
  video: "web.tasks.fileKind.video",
  pdf: "web.tasks.fileKind.pdf",
  archive: "web.tasks.fileKind.archive",
} as const satisfies Record<FileKind, string>;

export function fileKindName(t: Translate, kind: FileKind) {
  return t(kindNames[kind]);
}
