import { unstable_rethrow } from "next/navigation";
import { z } from "zod";

import {
  compareSpaceFile,
  fileCompareSelector,
  fileVersionSelector,
  getSpaceFile,
  listSpaceFiles,
  type FileComparison,
  type FileDetail,
} from "../../api/files";
import type { Discovery } from "../../api/discovery";
import {
  getFilePreviewListing,
  getFilePreviewText,
  type PlainFilePreview,
} from "../../api/previews";
import { readTask } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { previewKindForFile } from "../../file-kind";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { loadSinglePreview } from "../../server/preview-grants";
import { refusesSignIn } from "../../server/session";
import { browserRead } from "./browser-read";
import { readFileVersion } from "./file-version";
import { emptyResponse } from "./response";

const query = z.object({
  namespace: z.union([z.uuid(), liveSlug]),
  space: z.union([z.uuid(), liveSlug]),
  file: z.string().min(1),
  v: fileVersionSelector.optional(),
  compare: fileCompareSelector.optional(),
});

const sizeUnits: Readonly<Record<string, number>> = {
  B: 1,
  KB: 1_000,
  KiB: 1_024,
  MB: 1_000_000,
  MiB: 1_048_576,
  GB: 1_000_000_000,
  GiB: 1_073_741_824,
};

function previewLimit(value?: string) {
  const match = value?.match(/^(\d+)(B|KB|KiB|MB|MiB|GB|GiB)$/u);
  if (!match) return;
  const bytes = Number(match[1]) * (sizeUnits[match[2] ?? ""] ?? 0);
  if (Number.isSafeInteger(bytes) && bytes > 0) return bytes;
}

function requiresGrant(kind: string, kinds: readonly string[]) {
  switch (kind) {
    case "image":
    case "svg":
      return true;
    case "pdf":
      return kinds.includes("pdf");
    case "document":
    case "slides":
      return kinds.includes("office");
    case "video":
      return kinds.includes("media");
    case "page":
      return kinds.includes("page");
    default:
      return false;
  }
}

async function previewContent<T>(read: Promise<T>) {
  try {
    return await read;
  } catch (error) {
    unstable_rethrow(error);
    if (error instanceof WebApiError) {
      if (
        refusesSignIn(error) ||
        error.code === "session.second_step_required" ||
        error.status === 402 ||
        error.status === 403
      )
        throw error;
      if (
        error.code === "previews.not_ready" ||
        error.code === "not_found.generic"
      )
        return;
    }
    return null;
  }
}

async function readPlainPreview(
  namespace: string,
  file: FileDetail,
  discovery: Discovery,
): Promise<PlainFilePreview | undefined> {
  const selected = file.versions.find(({ number }) => number === file.version);
  const version =
    file.version_id ?? (selected && "id" in selected ? selected.id : undefined);
  if (!version) return;
  const kind = previewKindForFile(file.name, file.kind);
  const entry = await loadSinglePreview({
    namespaceId: namespace,
    spaceId: file.space.id,
    fileId: file.id,
    versionId: version,
    needsGrant: requiresGrant(kind, discovery.capabilities.preview_kinds),
  });
  if (entry.kind === "unreleased") return;
  const grant = "grant" in entry ? entry.grant : undefined;
  const preview =
    grant?.preview ?? ("preview" in entry ? entry.preview : undefined);
  const ready = (kind: string) =>
    preview?.renditions.some(
      (part) => part.kind === kind && part.state === "ready",
    );
  const input = { namespace, space: file.space.id, file: file.id, version };
  const [text, listing] = await Promise.all([
    kind !== "slides" && ready("text")
      ? previewContent(call(getFilePreviewText, input))
      : undefined,
    ready("listing")
      ? previewContent(call(getFilePreviewListing, input))
      : undefined,
  ]);
  const limit =
    preview?.reason === "over_limit"
      ? previewLimit(discovery.limits?.largest_preview)
      : undefined;
  const size = selected && "size" in selected ? selected.size : file.size;
  return {
    kind,
    grant,
    preview,
    overLimit:
      limit !== undefined && size !== undefined ? { size, limit } : undefined,
    text: text ?? undefined,
    listing: listing ?? undefined,
    fault: entry.kind === "fault" || text === null || listing === null,
  };
}

export async function readFileView(
  input: z.output<typeof query>,
  {
    discovery,
    released,
  }: { discovery: Discovery; released: ReadonlySet<string> },
) {
  const { compare, v, ...target } = input;
  const [from, to] = compare?.split("..") ?? [];
  const previewsReleased = isReleased("previews", released);
  const previews = !compare || previewsReleased;
  const pair = previews && from && to && from !== to ? { from, to } : undefined;
  const read = (v?: string) => call(getSpaceFile, { ...target, v });
  const initial = await readFileVersion(
    read,
    pair || !previews ? undefined : (from ?? v),
    { keepErased: !pair && previews },
  );
  let { file, notKept } = initial;
  const { newest } = initial;
  let comparison: FileComparison | undefined;
  let missingPair: string | undefined;
  const ignoredPair =
    !previews || ("link" in file && file.link) ? compare : undefined;
  if (pair && compare && !ignoredPair) {
    const live =
      !("tombstone" in file) && "versions" in file ? file : undefined;
    if (
      live &&
      ![pair.from, pair.to].every((number) =>
        live.versions.some((version) => String(version.number) === number),
      )
    ) {
      missingPair = compare;
    } else {
      comparison = await call(compareSpaceFile, {
        ...target,
        file: live?.id ?? target.file,
        ...pair,
      }).catch((error: unknown) => {
        if (error instanceof WebApiError && error.code === "validation.failed")
          return undefined;
        throw error;
      });
      if (!comparison) missingPair = compare;
      else if (comparison.unavailable === "deleted")
        return { kind: "erased-comparison", comparison } as const;
      else if (live?.version !== comparison.to.number) {
        const id = comparison.id;
        ({ file, notKept } = await readFileVersion(
          (v) => call(getSpaceFile, { ...target, file: id, v }),
          pair.to,
        ));
        if (!("version" in file) || file.version !== comparison.to.number) {
          comparison = undefined;
          missingPair = compare;
        }
      }
    }
  }
  if ("tombstone" in file)
    return {
      kind: "erased",
      ...file,
      newest,
      missingPair,
      ignoredPair,
    } as const;
  const task = file.task?.task_id;
  const scope = { namespace: target.namespace, space: file.space.id };
  const preview =
    previewsReleased && !file.link && !comparison
      ? readPlainPreview(target.namespace, file, discovery)
      : undefined;
  const taskRead = task
    ? Promise.all([
        call(listSpaceFiles, { ...scope, task, limit: 1 }).then(
          ({ items }) => items[0]?.files,
        ),
        !file.link
          ? call(readTask, { ...scope, task, limit: 1 }).then(
              (detail) => {
                const match = detail.result?.deliverables.find(
                  (item) => "id" in item && item.id === file.id,
                );
                return {
                  restorable: detail.state === "done",
                  review: match
                    ? {
                        state: detail.state,
                        review: detail.review,
                        resultVersion: detail.result_version,
                        waiting: Boolean(detail.review_request),
                        waitsOnId: detail.review_request?.waits_on?.id ?? null,
                        deliverableVersion:
                          "version" in match && match.version !== undefined
                            ? match.version
                            : file.version,
                      }
                    : undefined,
                };
              },
              () => ({ restorable: false, review: undefined }),
            )
          : { restorable: false, review: undefined },
      ])
    : Promise.resolve([
        undefined,
        { restorable: false, review: undefined },
      ] as const);
  const [[siblings, taskInfo], plainPreview] = await Promise.all([
    taskRead,
    preview,
  ]);
  return {
    kind: "open",
    file,
    siblings,
    restorable: taskInfo.restorable,
    review: taskInfo.review,
    notKept,
    ignoredPair,
    missingPair,
    comparison,
    previewsReleased,
    plainPreview,
  } as const;
}

export function GET(request: Request): Promise<Response> {
  return browserRead(request, query, async (input, _reader, context) => {
    try {
      return await readFileView(input, context);
    } catch (error) {
      if (error instanceof WebApiError && error.kind === "problem") {
        if (
          refusesSignIn(error) ||
          error.code === "session.second_step_required"
        )
          return emptyResponse(401);
        if (error.status === 402 || error.status === 403)
          return emptyResponse(403);
      }
      throw error;
    }
  });
}
