import { watchChanges, watchSpaceChanges } from "../../api/catch-up";
import { liveScope } from "../../live/scope";
import { stream } from "../../server/caller";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const query = new URL(request.url).searchParams;
    const names = ["namespace", "space", "live_view", "switcher"] as const;
    if (names.some((name) => query.getAll(name).length > 1))
      return emptyResponse(400);

    const scope = liveScope.safeParse(Object.fromEntries(query));
    if (!scope.success) return emptyResponse(400);

    const { namespace, space, liveView, switcher } = scope.data;
    const upstream = space
      ? await stream(
          watchSpaceChanges,
          { namespace, space, live_view: liveView, switcher },
          request,
        )
      : await stream(watchChanges, { namespace, switcher }, request);
    const contentType = upstream.headers.get("Content-Type");
    if (
      !upstream.body ||
      !contentType ||
      contentType.split(";")[0]?.trim().toLowerCase() !== "text/event-stream"
    ) {
      void upstream.body?.cancel().catch(() => undefined);
      return emptyResponse(502);
    }
    return new Response(upstream.body, {
      status: upstream.status,
      headers: { ...privateHeaders, "Content-Type": contentType },
    });
  } catch (error) {
    return readFailure(error);
  }
}
