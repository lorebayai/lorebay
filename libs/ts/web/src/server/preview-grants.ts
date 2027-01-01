import "server-only";

import { unstable_rethrow } from "next/navigation";

import {
  getFilePreview,
  issuePreviewGrants,
  type FilePreview,
  type TilePreviewEntry,
  type TilePreviewMap,
} from "../api/previews";
import { isReleased } from "../capabilities";
import { MAX_LIST_PAGE } from "../web-settings";
import { call, WebApiError } from "./caller";
import { getConfig } from "./config";
import { readReleasedSurfaces } from "./discovery";
import { refusesSignIn } from "./session";

export type PreviewTarget = {
  spaceId: string;
  fileId: string;
  versionId: string;
};

type GrantResult = Extract<TilePreviewEntry, { kind: "grant" }>;
type PurposeFallback = Extract<
  TilePreviewEntry,
  { kind: "purpose_not_offered" }
>;
type PreviewUnavailable = Extract<
  TilePreviewEntry,
  { kind: "missing" | "fault" }
>;
type TilePreviews = {
  ok: boolean;
  previews: ReadonlyMap<string, TilePreviewEntry>;
};
type PreviewRead = { kind: "read"; preview: FilePreview } | PreviewUnavailable;
type SinglePreview =
  | GrantResult
  | PurposeFallback
  | PreviewRead
  | { kind: "unreleased" }
  | { kind: "fault"; preview: FilePreview };

const purposeNotOffered = "previews.purpose_not_offered";

function previewFailure(
  error: unknown,
  strictPolicy: boolean,
): PreviewUnavailable {
  unstable_rethrow(error);
  if (error instanceof WebApiError) {
    if (
      refusesSignIn(error) ||
      error.code === "session.second_step_required" ||
      (strictPolicy && (error.status === 402 || error.status === 403))
    )
      throw error;
    if (error.code === "not_found.generic") return { kind: "missing" };
  }
  return { kind: "fault" };
}

async function issueRenditions(
  namespace: string,
  targets: readonly PreviewTarget[],
  strictPolicy = false,
) {
  try {
    const { items } = await call(issuePreviewGrants, {
      namespace,
      items: targets.map(({ versionId }) => ({
        version_id: versionId,
        purpose: "rendition" as const,
      })),
    });
    return items.length === targets.length
      ? ({ kind: "issued", items } as const)
      : ({ kind: "fault" } as const);
  } catch (error) {
    return previewFailure(error, strictPolicy);
  }
}

async function readPreview(
  namespace: string,
  { spaceId, fileId, versionId }: PreviewTarget,
  strictPolicy = false,
): Promise<PreviewRead> {
  try {
    const preview = await call(getFilePreview, {
      namespace,
      space: spaceId,
      file: fileId,
      version: versionId,
    });
    return { kind: "read", preview };
  } catch (error) {
    return previewFailure(error, strictPolicy);
  }
}

/** Issues one rendition grant per version, with bounded reads for versions without one. */
export async function loadTilePreviews({
  namespaceId,
  items,
}: {
  namespaceId: string;
  items: readonly PreviewTarget[];
}): Promise<TilePreviews> {
  const previews = new Map<string, TilePreviewEntry>();
  if (!items.length || !isReleased("previews", await readReleasedSurfaces()))
    return { ok: true, previews };
  const unique = [
    ...new Map(items.map((item) => [item.versionId, item])).values(),
  ];
  const fallbacks: PreviewTarget[] = [];
  for (let start = 0; start < unique.length; start += MAX_LIST_PAGE) {
    const batch = unique.slice(start, start + MAX_LIST_PAGE);
    const result = await issueRenditions(namespaceId, batch);
    if (result.kind !== "issued") return { ok: false, previews: new Map() };
    // The grant API pairs answers to requests by position, including refusals.
    for (const [index, slot] of result.items.entries()) {
      const target = batch[index];
      if (!target) continue;
      if ("grant" in slot) {
        previews.set(target.versionId, { kind: "grant", grant: slot.grant });
      } else if (slot.refusal.code === purposeNotOffered) {
        fallbacks.push(target);
      } else {
        previews.set(target.versionId, {
          kind: slot.refusal.code === "not_found.generic" ? "missing" : "fault",
        });
      }
    }
  }

  const atOnce = getConfig().lists.previewReadsAtOnce;
  for (let start = 0; start < fallbacks.length; start += atOnce) {
    await Promise.all(
      fallbacks.slice(start, start + atOnce).map(async (target) => {
        const read = await readPreview(namespaceId, target);
        previews.set(
          target.versionId,
          read.kind === "read"
            ? { ...read, kind: "purpose_not_offered" }
            : read,
        );
      }),
    );
  }
  return { ok: true, previews };
}

/** Returns a rendition grant or the preview state available through the ordinary read. */
export async function loadSinglePreview({
  namespaceId,
  needsGrant,
  ...target
}: PreviewTarget & {
  namespaceId: string;
  needsGrant: boolean;
}): Promise<SinglePreview> {
  if (!isReleased("previews", await readReleasedSurfaces()))
    return { kind: "unreleased" };
  if (!needsGrant) return readPreview(namespaceId, target, true);

  const result = await issueRenditions(namespaceId, [target], true);
  if (result.kind === "missing") return result;
  const slot = result.kind === "issued" ? result.items[0] : undefined;
  if (slot && "grant" in slot) return { kind: "grant", grant: slot.grant };
  if (slot?.refusal.code === "not_found.generic") return { kind: "missing" };

  const read = await readPreview(namespaceId, target, true);
  if (read.kind !== "read") return read;
  return {
    kind:
      slot?.refusal.code === purposeNotOffered
        ? "purpose_not_offered"
        : "fault",
    preview: read.preview,
  };
}

/** Issues tile previews and explicitly reports whether previews are released, even for empty lists. */
export async function loadTilePreviewMap({
  namespaceId,
  items,
}: {
  namespaceId: string;
  items: readonly PreviewTarget[];
}): Promise<TilePreviewMap> {
  const previewsReleased = isReleased("previews", await readReleasedSurfaces());
  if (!previewsReleased) {
    return { previewsReleased: false, ok: true, entries: {} };
  }
  const { ok, previews } = await loadTilePreviews({ namespaceId, items });
  return {
    previewsReleased: true,
    ok,
    entries: Object.fromEntries(previews),
  };
}
