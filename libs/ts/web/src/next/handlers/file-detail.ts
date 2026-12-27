import { z } from "zod";

import {
  fileVersionSelector,
  getSpaceFile,
  listSpaceFiles,
} from "../../api/files";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { deletedVersionFields, isDeletedVersion } from "./file-content";

const query = z.object({
  namespace: liveSlug,
  space: liveSlug,
  file: z.string().min(1),
  v: fileVersionSelector.optional(),
});

export async function readFileView(input: z.output<typeof query>) {
  const file = await call(getSpaceFile, input).catch((error: unknown) => {
    if (isDeletedVersion(error)) return deletedVersionFields(error);
    throw error;
  });
  if ("tombstone" in file) return { kind: "erased", ...file } as const;
  const siblings = file.task
    ? (
        await call(listSpaceFiles, {
          namespace: input.namespace,
          space: input.space,
          task: file.task.key,
          limit: 1,
        })
      ).items[0]?.files
    : undefined;
  return { kind: "open", file, siblings } as const;
}

export function GET(request: Request): Promise<Response> {
  return browserRead(request, query, readFileView);
}
