import { z } from "zod";

import {
  commentRecordKind,
  commentRecordTarget,
  listEntryComments,
  listFileComments,
  listProposalComments,
  listResultComments,
} from "../../api/comments";
import { call } from "../../server/caller";
import { browserRead } from "./browser-read";
import { busyResponse, emptyResponse } from "./response";

const querySchema = z.object({
  namespace: z.uuid(),
  space: z.uuid(),
  recordKind: commentRecordKind,
  record: z.string().min(1),
  cursor: z.string().min(1).optional(),
  limit: z.coerce.number().int().min(1).max(100).optional(),
});

export function GET(request: Request): Promise<Response> {
  return browserRead(
    request,
    querySchema,
    async ({ recordKind, record, ...rest }) => {
      const target = commentRecordTarget.safeParse({ recordKind, record });
      if (!target.success) return emptyResponse(400);
      try {
        switch (target.data.recordKind) {
          case "file":
            return await call(
              listFileComments,
              { ...rest, file: target.data.record },
              { signal: request.signal },
            );
          case "entry":
            return await call(
              listEntryComments,
              { ...rest, key: target.data.record },
              { signal: request.signal },
            );
          case "proposal":
            return await call(
              listProposalComments,
              { ...rest, proposal: target.data.record },
              { signal: request.signal },
            );
          case "result":
            return await call(
              listResultComments,
              { ...rest, task: target.data.record },
              { signal: request.signal },
            );
        }
      } catch (error) {
        const busy = busyResponse(error);
        if (busy) return busy;
        throw error;
      }
    },
    "comments",
  );
}
