import "server-only";

import { listAgents } from "../../api/agents";
import {
  listSpaceFilesRanked,
  listSpaceFileTasks,
  searchSpaceFiles,
  type FileHitGroup,
  type FileMatchCount,
  type RankedSpaceFile,
} from "../../api/files";
import type { TilePreviewEntry } from "../../api/previews";
import { isReleased } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readReleasedSurfaces } from "../../server/discovery";
import { loadTilePreviewMap } from "../../server/preview-grants";
import { MAX_LIST_PAGE } from "../../web-settings";
import { busyResponse, emptyResponse, readFailure } from "../handlers/response";

export type FilesTaskOption = {
  readonly task_id: string;
  readonly key: string;
  readonly title: string;
};

export type FilesListPayload = {
  readonly mode: "list";
  readonly namespaceId: string;
  readonly spaceId: string;
  readonly items: readonly RankedSpaceFile[];
  readonly next_cursor: string | null;
  readonly hasAgent?: boolean;
  readonly spaceIsLarge: boolean;
  readonly hasFiles: boolean;
  readonly tasks?: readonly FilesTaskOption[];
  readonly selectedTask?: FilesTaskOption;
  readonly previewsReleased: boolean;
  readonly tilePreviews: Record<string, TilePreviewEntry>;
  readonly readAt: number;
};

export type FilesSearchPayload = {
  readonly mode: "search";
  readonly namespaceId: string;
  readonly spaceId: string;
  readonly items: readonly FileHitGroup[];
  readonly matches: readonly FileMatchCount[];
  readonly next_cursor: string | null;
  readonly spaceIsLarge: boolean;
  readonly hasFiles: boolean;
  readonly previewsReleased: boolean;
  readonly tilePreviews: Record<string, TilePreviewEntry>;
  readonly readAt: number;
};

export type FilesPayload = FilesListPayload | FilesSearchPayload;

const searchValidationFields = ["q", "sort", "group", "task", "name"];

function probeFileThreshold(
  namespace: string,
  space: string,
  searchAfter: number,
) {
  return call(listSpaceFilesRanked, {
    namespace,
    space,
    group: "none",
    limit: Math.min(searchAfter + 1, MAX_LIST_PAGE),
  })
    .then((probe) => ({
      spaceIsLarge:
        probe.items.length > searchAfter || probe.next_cursor !== null,
      hasFiles: probe.items.length > 0,
    }))
    .catch(() => ({ spaceIsLarge: false, hasFiles: false }));
}

export async function readFiles(input: {
  namespace: string;
  space: string;
  q?: string;
  sort?: "best" | "newest";
  task?: string;
  name?: string;
  cursor?: string;
  checkAgent?: "1";
}): Promise<FilesPayload | Response> {
  const { largeRows: limit, searchAfter } = getConfig().lists;
  if (input.q !== undefined) {
    const released = await readReleasedSurfaces();
    if (!isReleased("file_search", released)) return emptyResponse(501);
    try {
      const [answer, threshold] = await Promise.all([
        call(searchSpaceFiles, {
          namespace: input.namespace,
          space: input.space,
          q: input.q,
          sort: input.sort,
          group: "task",
          task: input.task,
          name: input.name,
          cursor: input.cursor,
          limit,
        }),
        probeFileThreshold(input.namespace, input.space, searchAfter),
      ]);
      const previews = await loadTilePreviewMap({
        namespaceId: input.namespace,
        items: answer.items.flatMap((group) =>
          group.files.flatMap((file) =>
            !file.link &&
            file.version_id &&
            (file.match.version === null || file.match.version === file.version)
              ? [
                  {
                    spaceId: input.space,
                    fileId: file.id,
                    versionId: file.version_id,
                  },
                ]
              : [],
          ),
        ),
      });
      return {
        mode: "search",
        namespaceId: input.namespace,
        spaceId: input.space,
        items: answer.items,
        matches: answer.matches,
        next_cursor: answer.next_cursor,
        spaceIsLarge: threshold.spaceIsLarge,
        hasFiles: threshold.hasFiles,
        previewsReleased: previews.previewsReleased,
        tilePreviews: previews.entries,
        readAt: Date.now(),
      };
    } catch (error) {
      const busy = busyResponse(error);
      if (busy) return busy;
      if (error instanceof WebApiError && error.status === 501) {
        return emptyResponse(501);
      }
      return readFailure(error, searchValidationFields);
    }
  }

  const isUnfilteredFirstPage = !input.task && !input.name && !input.cursor;
  const [answer, threshold] = await Promise.all([
    call(listSpaceFilesRanked, {
      namespace: input.namespace,
      space: input.space,
      group: "none",
      task: input.task,
      name: input.name,
      cursor: input.cursor,
      limit,
    }),
    isUnfilteredFirstPage
      ? undefined
      : probeFileThreshold(input.namespace, input.space, searchAfter),
  ]);

  const spaceIsLarge = threshold
    ? threshold.spaceIsLarge
    : answer.items.length > searchAfter || answer.next_cursor !== null;
  const hasFiles = threshold ? threshold.hasFiles : answer.items.length > 0;

  let tasks: readonly FilesTaskOption[] | undefined;
  let selectedTask: FilesTaskOption | undefined;
  if (spaceIsLarge || input.task || input.name) {
    const taskAnswer = await call(listSpaceFileTasks, {
      namespace: input.namespace,
      space: input.space,
      limit: MAX_LIST_PAGE,
      task: input.task,
    }).catch(() => undefined);
    if (taskAnswer) {
      tasks = taskAnswer.items.map((task) => ({
        task_id: task.task_id,
        key: task.key,
        title: task.title,
      }));
      if (taskAnswer.selected) {
        selectedTask = {
          task_id: taskAnswer.selected.task_id,
          key: taskAnswer.selected.key,
          title: taskAnswer.selected.title,
        };
      }
    }
  }

  let hasAgent: boolean | undefined;
  const trulyEmpty =
    answer.items.length === 0 &&
    answer.next_cursor === null &&
    !input.task &&
    !input.name &&
    !input.cursor;
  if (trulyEmpty && input.checkAgent === "1") {
    try {
      const released = await readReleasedSurfaces();
      if (isReleased("my_agents", released)) {
        const agents = await call(listAgents, {
          namespace: input.namespace,
          connection: ["connected"],
          limit: 1,
        });
        hasAgent = agents.items.length > 0;
      }
    } catch {
      hasAgent = true;
    }
  }

  const previews = await loadTilePreviewMap({
    namespaceId: input.namespace,
    items: answer.items.flatMap((item) =>
      !item.link && item.version_id
        ? [
            {
              spaceId: input.space,
              fileId: item.id,
              versionId: item.version_id,
            },
          ]
        : [],
    ),
  });

  return {
    mode: "list",
    namespaceId: input.namespace,
    spaceId: input.space,
    items: answer.items,
    next_cursor: answer.next_cursor,
    ...(hasAgent !== undefined ? { hasAgent } : {}),
    spaceIsLarge,
    hasFiles,
    ...(tasks ? { tasks } : {}),
    ...(selectedTask ? { selectedTask } : {}),
    previewsReleased: previews.previewsReleased,
    tilePreviews: previews.entries,
    readAt: Date.now(),
  };
}
