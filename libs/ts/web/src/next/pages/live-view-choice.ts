import "server-only";

import {
  DEFAULT_LIVE_VIEW_CHOICE,
  getLiveViewChoice,
  type LiveViewChoice,
} from "../../api/view-choices";
import { call, WebApiError } from "../../server/caller";

export async function readViewChoice(
  namespace: string,
): Promise<LiveViewChoice> {
  try {
    return await call(getLiveViewChoice, { namespace });
  } catch (error) {
    if (error instanceof WebApiError && error.status === 401) throw error;
    return DEFAULT_LIVE_VIEW_CHOICE;
  }
}
