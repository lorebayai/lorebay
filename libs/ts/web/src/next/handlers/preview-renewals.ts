import { unstable_rethrow } from "next/navigation";

import { previewRenewalInput, renewPreviewGrants } from "../../api/previews";
import { isReleased } from "../../capabilities";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import {
  AccountStoreUnreachable,
  getViewer,
  refusesSignIn,
} from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

export async function POST(request: Request): Promise<Response> {
  if (request.headers.get("X-Lorebay-Request") !== "1")
    return emptyResponse(403);
  try {
    if (!(await getViewer())) return emptyResponse(401);
    if (!isReleased("previews", await readReleasedSurfaces()))
      return emptyResponse(404);
    const parsed = previewRenewalInput.safeParse(
      await request.json().catch(() => undefined),
    );
    if (!parsed.success) return emptyResponse(400);
    const answer = await call(renewPreviewGrants, parsed.data, {
      signal: request.signal,
    });
    return Response.json(answer, { headers: privateHeaders });
  } catch (error) {
    unstable_rethrow(error);
    if (error instanceof WebApiError) {
      if (refusesSignIn(error) || error.code === "session.second_step_required")
        return emptyResponse(401);
      return readFailure(error);
    }
    if (error instanceof AccountStoreUnreachable) return emptyResponse(503);
    // Unknown errors may carry the request body and its grant tokens.
    return emptyResponse(500);
  }
}
