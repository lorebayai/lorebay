import "server-only";

import { listAgents } from "../../api/agents";
import {
  listSpaceFilesRanked,
  searchSpaceFiles,
  type FileHitGroup,
  type FileMatchCount,
  type RankedSpaceFile,
} from "../../api/files";
import { isReleased } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import { getConfig } from "../../server/config";
import { readReleasedSurfaces } from "../../server/discovery";
import {
  busyResponse,
  emptyResponse,
  privateHeaders,
  readFailure,
} from "../handlers/response";

export type FilesListPayload = {
  readonly mode: "list";
  readonly namespaceId: string;
  readonly spaceId: string;
  readonly items: readonly RankedSpaceFile[];
  readonly next_cursor: string | null;
  readonly hasAgent?: boolean;
  readonly readAt: number;
};

export type FilesSearchPayload = {
  readonly mode: "search";
  readonly namespaceId: string;
  readonly spaceId: string;
  readonly items: readonly FileHitGroup[];
  readonly matches: readonly FileMatchCount[];
  readonly next_cursor: string | null;
  readonly readAt: number;
};

export type FilesPayload = FilesListPayload | FilesSearchPayload;

const searchValidationFields = ["q", "sort", "group", "task", "name"];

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
  const limit = getConfig().lists.largeRows;
  if (input.q !== undefined) {
    const released = await readReleasedSurfaces();
    if (!isReleased("file_search", released)) return emptyResponse(501);
    try {
      const answer = await call(searchSpaceFiles, {
        namespace: input.namespace,
        space: input.space,
        q: input.q,
        sort: input.sort,
        group: "task",
        task: input.task,
        name: input.name,
        cursor: input.cursor,
        limit,
      });
      return {
        mode: "search",
        namespaceId: input.namespace,
        spaceId: input.space,
        items: answer.items,
        matches: answer.matches,
        next_cursor: answer.next_cursor,
        readAt: Date.now(),
      };
    } catch (error) {
      const busy = busyResponse(error);
      if (busy) return busy;
      if (error instanceof WebApiError && error.status === 501) {
        return emptyResponse(501);
      }
      if (
        error instanceof WebApiError &&
        error.status === 422 &&
        error.code === "validation.failed"
      ) {
        const field = error.fieldErrors?.find(({ field }) =>
          searchValidationFields.includes(field),
        )?.field;
        if (field) {
          return Response.json(
            { field },
            { status: 422, headers: privateHeaders },
          );
        }
      }
      return readFailure(error, searchValidationFields);
    }
  }

  const answer = await call(listSpaceFilesRanked, {
    namespace: input.namespace,
    space: input.space,
    group: "none",
    task: input.task,
    name: input.name,
    cursor: input.cursor,
    limit,
  });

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

  return {
    mode: "list",
    namespaceId: input.namespace,
    spaceId: input.space,
    items: answer.items,
    next_cursor: answer.next_cursor,
    ...(hasAgent !== undefined ? { hasAgent } : {}),
    readAt: Date.now(),
  };
}
