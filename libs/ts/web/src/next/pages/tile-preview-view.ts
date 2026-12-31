"use client";

import type {
  FileCoverPreview,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import {
  AudioLines,
  File,
  FileArchive,
  FileCode,
  FileText,
  Film,
  Globe,
  Image,
  Link2,
  Mail,
  Presentation,
  Sheet,
  type LucideIcon,
} from "lucide-react";

import {
  chooseStillWidth,
  previewPartUrl,
  type FilePreview,
  type TilePreviewEntry,
} from "../../api/previews";
import { renewStillOnce } from "./use-preview-renewals";

const stillWidths = [240, 480, 960] as const;

const extensionKinds: Readonly<Record<string, string>> = {
  png: "image",
  jpg: "image",
  jpeg: "image",
  gif: "image",
  webp: "image",
  bmp: "image",
  ico: "image",
  tif: "image",
  tiff: "image",
  avif: "image",
  heic: "image",
  svg: "svg",
  pdf: "pdf",
  md: "markdown",
  markdown: "markdown",
  mdx: "markdown",
  txt: "plain_text",
  log: "plain_text",
  csv: "csv",
  tsv: "csv",
  json: "json",
  doc: "document",
  docx: "document",
  odt: "document",
  fodt: "document",
  rtf: "document",
  ppt: "slides",
  pptx: "slides",
  odp: "slides",
  fodp: "slides",
  xls: "spreadsheet",
  xlsx: "spreadsheet",
  ods: "spreadsheet",
  fods: "spreadsheet",
  mp4: "video",
  mov: "video",
  webm: "video",
  mkv: "video",
  avi: "video",
  mp3: "audio",
  wav: "audio",
  ogg: "audio",
  m4a: "audio",
  flac: "audio",
  aac: "audio",
  html: "page",
  htm: "page",
  zip: "archive",
  tar: "archive",
  gz: "archive",
  tgz: "archive",
  bz2: "archive",
  xz: "archive",
  "7z": "archive",
  rar: "archive",
  rs: "code",
  ts: "code",
  tsx: "code",
  js: "code",
  jsx: "code",
  py: "code",
  go: "code",
  java: "code",
  kt: "code",
  c: "code",
  cpp: "code",
  h: "code",
  hpp: "code",
  cs: "code",
  rb: "code",
  php: "code",
  sh: "code",
  bash: "code",
  zsh: "code",
  sql: "code",
  yaml: "code",
  yml: "code",
  toml: "code",
  xml: "code",
  css: "code",
  scss: "code",
  env: "code",
  ini: "code",
  cfg: "code",
  conf: "code",
  properties: "code",
};

const kindIcons: Readonly<Record<string, LucideIcon>> = {
  image: Image,
  svg: Image,
  pdf: FileText,
  document: FileText,
  markdown: FileText,
  plain_text: FileText,
  slides: Presentation,
  deck: Presentation,
  csv: Sheet,
  spreadsheet: Sheet,
  sheet: Sheet,
  code: FileCode,
  json: FileCode,
  video: Film,
  audio: AudioLines,
  archive: FileArchive,
  page: Globe,
  link: Link2,
  email: Mail,
};

export function fileExtension(name: string): string {
  const slash = name.lastIndexOf("/");
  const base = slash >= 0 ? name.slice(slash + 1) : name;
  const dot = base.lastIndexOf(".");
  if (dot <= 0 || dot >= base.length - 1) return "";
  return base.slice(dot).toLowerCase();
}

export function formatDurationMs(ms: number): string {
  const totalSeconds = Math.max(
    0,
    Math.floor(Number.isFinite(ms) ? ms / 1000 : 0),
  );
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  return hours > 0
    ? `${String(hours)}:${pad(minutes)}:${pad(seconds)}`
    : `${String(minutes)}:${pad(seconds)}`;
}

export function previewKindForFile(name: string, serverKind?: string): string {
  const explicit = serverKind?.trim().toLowerCase();
  if (explicit) return explicit;
  const slash = name.lastIndexOf("/");
  const base = (slash >= 0 ? name.slice(slash + 1) : name).toLowerCase();
  if (base === ".env" || base.startsWith(".env.")) return "code";
  const ext = fileExtension(base).slice(1);
  return Object.hasOwn(extensionKinds, ext)
    ? (extensionKinds[ext] ?? "other")
    : "other";
}

function previewKindIcon(kind: string): LucideIcon {
  return Object.hasOwn(kindIcons, kind) ? (kindIcons[kind] ?? File) : File;
}

function factPreview(
  preview: FilePreview,
  resolvedKind: string,
  icon: LucideIcon,
): FileThumbnailPreview | undefined {
  const { facts } = preview;
  if (
    (resolvedKind === "csv" || resolvedKind === "spreadsheet") &&
    facts.rows != null &&
    facts.columns != null
  ) {
    return { kind: "sheet", rows: facts.rows, cols: facts.columns };
  }
  if (resolvedKind === "audio" && facts.duration_ms != null) {
    return {
      kind: "audio",
      icon,
      duration: formatDurationMs(facts.duration_ms),
    };
  }
  if (resolvedKind === "archive" && facts.entries != null) {
    return { kind: "archive", icon, entries: facts.entries };
  }
  if (resolvedKind === "video" && facts.duration_ms != null) {
    return {
      kind: "video",
      duration: formatDurationMs(facts.duration_ms),
      glyph: icon,
    };
  }
  return undefined;
}

export function buildTilePreview({
  entry,
  previewsReleased,
  kind,
  name,
  size,
  webBase,
  namespaceId,
  renderedPx,
  sizes,
  legacyCover,
}: {
  entry?: TilePreviewEntry;
  previewsReleased: boolean;
  kind?: string;
  name: string;
  size: string;
  webBase: string;
  namespaceId: string;
  renderedPx: number;
  sizes?: string;
  legacyCover: FileCoverPreview;
}): FileThumbnailPreview {
  if (legacyCover.kind === "link" || kind === "link") {
    return { kind: "cover", file: legacyCover };
  }

  const resolvedKind = previewKindForFile(name, kind);
  const icon = previewKindIcon(resolvedKind);
  const fallback = { icon, extension: fileExtension(name), size };

  if (!previewsReleased) {
    return { kind: "kind", ...fallback };
  }

  if (!entry || entry.kind === "fault" || entry.kind === "missing") {
    return { kind: "kind", ...fallback };
  }

  if (entry.kind === "grant") {
    const { grant } = entry;
    const still = grant.preview.renditions.find(
      (rendition) => rendition.kind === "still",
    );
    if (still?.state === "ready") {
      const src = previewPartUrl(
        grant.address,
        `still/${String(chooseStillWidth(renderedPx))}`,
      );
      const srcSet = stillWidths
        .map(
          (width) =>
            `${previewPartUrl(grant.address, `still/${String(width)}`)} ${String(width)}w`,
        )
        .join(", ");
      const isVideo = resolvedKind === "video";
      const duration =
        isVideo && grant.preview.facts.duration_ms != null
          ? formatDurationMs(grant.preview.facts.duration_ms)
          : undefined;
      return {
        kind: "still",
        src,
        srcSet,
        sizes,
        video: isVideo || undefined,
        duration,
        fallback,
        onRenew: (signal) =>
          renewStillOnce(webBase, namespaceId, grant.token, signal),
      };
    }
    if (
      still ? still.state === "preparing" : grant.preview.state === "preparing"
    ) {
      return { kind: "preparing", icon };
    }
    return (
      factPreview(grant.preview, resolvedKind, icon) ?? {
        kind: "kind",
        ...fallback,
      }
    );
  }

  if (entry.preview.state === "preparing") {
    return { kind: "preparing", icon };
  }
  return (
    factPreview(entry.preview, resolvedKind, icon) ?? {
      kind: "kind",
      ...fallback,
    }
  );
}
