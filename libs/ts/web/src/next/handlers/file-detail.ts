import { z } from "zod";

import {
  compareSpaceFile,
  fileCompareSelector,
  fileVersionSelector,
  getSpaceFile,
  listSpaceFiles,
  type FileComparison,
} from "../../api/files";
import { readTask } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { readReleasedSurfaces } from "../../server/discovery";
import { liveSlug } from "../../live/scope";
import { call, WebApiError } from "../../server/caller";
import { refusesSignIn } from "../../server/session";
import { browserRead } from "./browser-read";
import { readFileVersion } from "./file-version";
import { emptyResponse } from "./response";

const query = z.object({
  namespace: liveSlug,
  space: liveSlug,
  file: z.string().min(1),
  v: fileVersionSelector.optional(),
  compare: fileCompareSelector.optional(),
});

export async function readFileView(input: z.output<typeof query>) {
  const { compare, v, ...target } = input;
  const [from, to] = compare?.split("..") ?? [];
  const previews =
    !compare || isReleased("previews", await readReleasedSurfaces());
  const pair = previews && from && to && from !== to ? { from, to } : undefined;
  const read = (v?: string) => call(getSpaceFile, { ...target, v });
  let { file, notKept } = await readFileVersion(
    read,
    pair || !previews ? undefined : (from ?? v),
  );
  let comparison: FileComparison | undefined;
  let missingPair: string | undefined;
  const ignoredPair =
    !previews || ("link" in file && file.link) ? compare : undefined;
  if (pair && compare && !ignoredPair) {
    const live = "id" in file ? file : undefined;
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
    return { kind: "erased", ...file, missingPair, ignoredPair } as const;
  const task = file.task?.task_id;
  const scope = { namespace: target.namespace, space: file.space.id };
  const [siblings, taskInfo] = task
    ? await Promise.all([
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
    : [undefined, { restorable: false, review: undefined }];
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
  } as const;
}

export function GET(request: Request): Promise<Response> {
  return browserRead(request, query, async (input) => {
    try {
      return await readFileView(input);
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
