import { getInboxCounts } from "../../api/notifications";
import { listRequests } from "../../api/requests";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { getViewer } from "../../server/session";
import { emptyResponse, privateHeaders, readFailure } from "./response";

export async function GET(request: Request): Promise<Response> {
  try {
    if (!(await getViewer())) return emptyResponse(401);
    const query = new URL(request.url).searchParams;
    const namespace = liveSlug.safeParse(query.get("namespace"));
    if (!namespace.success) return emptyResponse(400);

    const [inbox, requests] = await Promise.all([
      call(getInboxCounts, { namespace: namespace.data }),
      call(listRequests, {
        namespace: namespace.data,
        view: "waiting",
        limit: 1,
      }),
    ]);
    const spaces = requests.counts;
    const waiting = Object.values(spaces).reduce(
      (total, count) => total + count,
      0,
    );
    return Response.json(
      { unread: inbox.unread, waiting, spaces },
      { headers: privateHeaders },
    );
  } catch (error) {
    return readFailure(error);
  }
}
