import type { FileKind } from "@lorebay/ui/file-thumbnail";
import type { Doc } from "@lorebay/ui/result-reader";

export type FileGroup = "review" | "support" | "links";
export type FileMark = "Checked" | "Returned" | "Accepted";
export type FileRecord = {
  id: string;
  title: string;
  filename?: string;
  kind: FileKind;
  group: FileGroup;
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
