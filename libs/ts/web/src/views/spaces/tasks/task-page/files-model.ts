import type { FileKind } from "@lorebay/ui/file-thumbnail";
import type { Doc } from "@lorebay/ui/result-reader";
import {
  allowedRouteHref,
  allowedSourceHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";

type FileGroup = "review" | "support" | "links";
type FileMark = "Checked" | "Returned" | "Accepted";
export type FileRecord = {
  id: string;
  spaceId: string;
  taskId: string;
  title: string;
  filename?: string;
  kind: FileKind;
  group: FileGroup;
  /** Bytes. */
  size?: number;
  version?: number;
  newerCopy?: { number: number; href: string };
  versionOne?: string;
  summary: string;
  place?: string;
  mark?: FileMark;
  hiddenRun?: { label: string; words: string };
  host?: string;
  sourceMark?: string;
  url?: string;
  preview?: "none" | "scanning";
  draft?: boolean;
  document?: Doc;
  asset?: { url: string; thumbnail?: string; alt?: string };
  download?: { url: string } | { text: string; type?: string };
  extracted?: boolean;
  tombstone?: string;
};

const fileRoutes = ["file", "file_link", "goal_check_file"] as const;

export function projectTaskFile(
  file: FileRecord,
  scope: SceneNavigation & { taskId: string },
): FileRecord | undefined {
  const { spaceId, taskId, navigation, webBase = "" } = scope;
  if (!file.id || file.spaceId !== spaceId || file.taskId !== taskId) return;
  const source = (href?: string) =>
    allowedSourceHref(webBase, navigation, href, fileRoutes, { spaceId });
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
      ? source(file.download.url)
      : undefined;
  return {
    ...file,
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
    download:
      file.download && "text" in file.download
        ? file.download
        : downloadUrl
          ? { url: downloadUrl }
          : undefined,
  };
}

export function fileWarning(file: FileRecord) {
  if (file.hiddenRun) return file.hiddenRun.label;
  if (
    file.extracted === false ||
    (file.extracted === undefined &&
      ["image", "video", "archive"].includes(file.kind))
  )
    return "Not scanned for secrets";
  return undefined;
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

export function versionText(file: FileRecord) {
  if (file.draft) return "Draft";
  if (file.kind === "link") return "Live link";
  return file.version === undefined
    ? undefined
    : `Version ${String(file.version)}`;
}

const kilobyte = 1024;
const megabyte = kilobyte * 1024;
const gigabyte = megabyte * 1024;

export function sizeText(bytes: number) {
  if (bytes < kilobyte) return `${String(bytes)} B`;
  const [value, unit] =
    bytes < megabyte
      ? [bytes / kilobyte, "KB"]
      : bytes < gigabyte
        ? [bytes / megabyte, "MB"]
        : [bytes / gigabyte, "GB"];
  return `${String(Number(value.toFixed(value >= 10 ? 0 : 1)))} ${unit}`;
}

export function fileKindName(kind: FileKind) {
  return {
    document: "Document",
    email: "Email",
    sheet: "Spreadsheet",
    link: "Link",
    deck: "Slide deck",
    image: "Image",
    video: "Video",
    pdf: "PDF",
    archive: "Archive",
  }[kind];
}
