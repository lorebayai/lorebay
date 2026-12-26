import "server-only";

import { listSpacePins } from "../api/pins";
import { call, WebApiError } from "./caller";

export type RecordPinKind = "entry" | "file" | "link" | "live_view";

export type RecordPinState =
  | { recordId: string; pinned: false }
  | {
      recordId: string;
      pinned: true;
      place?: number;
      version?: number;
      by?: string;
      pinnedBy?: string;
    };

export async function readRecordPin(
  namespace: string,
  space: string,
  kind: RecordPinKind,
  targetId: string,
  reader: string,
): Promise<RecordPinState | undefined> {
  try {
    let cursor: string | undefined;
    do {
      const answer = await call(listSpacePins, {
        namespace,
        space,
        kind,
        limit: 100,
        cursor,
      });
      const found = answer.items.find((item) => item.target.id === targetId);
      if (found) {
        return {
          recordId: targetId,
          pinned: true,
          place: found.place,
          version: found.version?.number,
          by: found.pinned_by.name,
          pinnedBy:
            found.pinned_by.id === reader ? undefined : found.pinned_by.name,
        };
      }
      cursor = answer.next_cursor ?? undefined;
    } while (cursor);
    return { recordId: targetId, pinned: false };
  } catch (error) {
    if (error instanceof WebApiError && error.status !== 401) return undefined;
    throw error;
  }
}
