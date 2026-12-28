import { z } from "zod";

import { getNamespace, listNamespaces } from "../../api/namespaces";
import { readerChangedHeader } from "../../live/session-headers";
import { liveSlug } from "../../live/scope";
import { accountDeletedHeader } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { frameAvailability, readFrameCounts } from "../../server/frame-counts";
import { getViewer, refusesSignIn } from "../../server/session";
import { requestLocale } from "../../server/request-locale";
import { emptyResponse, privateHeaders, readFailure } from "./response";

const switcherSpaces = z.array(z.uuid()).min(1).max(100);

function accountDeletedResponse(): Response {
  return new Response(null, {
    status: 401,
    headers: { ...privateHeaders, "X-Lorebay-Account-Deleted": "1" },
  });
}

export async function GET(request: Request): Promise<Response> {
  try {
    const viewer = await getViewer();
    if (!viewer) {
      return request.headers.get(accountDeletedHeader) === "1"
        ? accountDeletedResponse()
        : emptyResponse(401);
    }
    const query = new URL(request.url).searchParams;
    const reader = query.get("reader");
    if (reader !== null && reader !== viewer.userId) {
      const response = emptyResponse(401);
      response.headers.set(readerChangedHeader, "1");
      return response;
    }
    if (!query.has("namespace") && reader !== null) {
      await call(listNamespaces, { limit: 1 });
      return emptyResponse(204);
    }
    const namespace = liveSlug.safeParse(query.get("namespace"));
    if (!namespace.success) return emptyResponse(400);
    const spaces = query.getAll("spaces");
    const checked =
      spaces.length === 0
        ? undefined
        : switcherSpaces.safeParse(spaces.flatMap((value) => value.split(",")));
    if (checked && !checked.success) return emptyResponse(400);

    const record = await call(getNamespace, {
      namespace: namespace.data,
    });
    const availability = frameAvailability(
      await readDiscovery(),
      { ...record, permissions: new Set(record.permissions) },
      (await requestLocale(request.headers)) ?? "en",
    );
    const counts = await readFrameCounts(
      record.id,
      availability,
      checked?.data,
    );
    return Response.json(counts, { headers: privateHeaders });
  } catch (error) {
    if (error instanceof WebApiError && error.kind === "problem") {
      if (error.code === "caller.account_deleted") {
        return accountDeletedResponse();
      }
      if (refusesSignIn(error) || error.code === "session.second_step_required")
        return emptyResponse(401);
      if (error.status === 402 || error.status === 403)
        return emptyResponse(403);
    }
    return readFailure(error);
  }
}
