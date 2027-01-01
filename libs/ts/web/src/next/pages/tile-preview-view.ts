"use client";

import type {
  FileCoverPreview,
  FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import type { LucideIcon } from "lucide-react";

import {
  chooseStillWidth,
  previewPartUrl,
  type FilePreview,
  type TilePreviewEntry,
} from "../../api/previews";
import {
  fileExtension,
  previewKindForFile,
  previewKindIcon,
} from "../../file-kind";
import { renewStillOnce } from "./use-preview-renewals";

const stillWidths = [240, 480, 960] as const;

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
