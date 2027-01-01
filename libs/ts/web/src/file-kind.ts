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

export function previewKindIcon(kind: string): LucideIcon {
  return Object.hasOwn(kindIcons, kind) ? (kindIcons[kind] ?? File) : File;
}

/** The icon the Files list draws for a file of this name. */
export function fileKindIcon(name: string): LucideIcon {
  return previewKindIcon(previewKindForFile(name));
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
