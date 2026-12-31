import { listAgents } from "../../api/agents";
import { getNamespace } from "../../api/namespaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { readAllSpaces } from "../../server/frame";
import { modeShows } from "../../server/frame-counts";
import { readAllPeople } from "../../server/people-data";
import { getViewer } from "../../server/session";
import { requestLocale } from "../../server/request-locale";
import {
  agentsQuery,
  apiInput,
  registryApiInput,
  registryQuery,
} from "../pages/agents-data";
import {
  readRegistryFacts,
  withRegistryDisconnections,
  readAgentPageFacts,
} from "../pages/agents-enrichment";
import { emptyResponse, privateHeaders, readFailure } from "./response";

function paramValue(
  params: URLSearchParams,
  key: string,
): string | string[] | undefined {
  const values = params.getAll(key);
  if (values.length === 0) return undefined;
  return values.length === 1 ? values[0] : values;
}

export async function GET(request: Request): Promise<Response> {
  try {
    const viewer = await getViewer();
    if (!viewer) return emptyResponse(401);
    const params = new URL(request.url).searchParams;
    if (params.getAll("namespace").length > 1) return emptyResponse(400);
    const namespace = liveSlug.safeParse(params.get("namespace"));
    if (!namespace.success) return emptyResponse(400);

    if (
      params.getAll("all").length > 1 ||
      (params.has("all") && params.get("all") !== "true")
    ) {
      return emptyResponse(400);
    }
    const registryScope = params.get("all") === "true" || params.has("sponsor");

    const discovery = await readDiscovery();
    const requiredSurface = registryScope ? "agent_registry" : "my_agents";
    if (!isReleased(requiredSurface, new Set(discovery.surfaces)))
      return emptyResponse(404);
    const record = await call(getNamespace, { namespace: namespace.data });
    const locale = await requestLocale(request.headers);
    if (!modeShows(discovery, record, locale, requiredSurface))
      return emptyResponse(404);
    if (registryScope && record.kind === "personal") return emptyResponse(404);
    if (registryScope && !record.permissions.includes("manage_agents"))
      return emptyResponse(403);

    const requestedSpaces = params.getAll("space");
    const [memberSpaces, people] = await Promise.all([
      requestedSpaces.length ? readAllSpaces(record.id) : Promise.resolve([]),
      registryScope && params.has("sponsor")
        ? readAllPeople(record.id)
        : Promise.resolve([]),
    ]);
    const cursor = params.get("cursor")?.trim() || undefined;
    if (params.getAll("resolved_requests_cursor").length > 1) {
      return emptyResponse(400);
    }
    const resolvedRequestsCursor =
      params.get("resolved_requests_cursor")?.trim() || undefined;
    if (resolvedRequestsCursor && !registryScope) {
      return emptyResponse(400);
    }
    const parsedRegistryQuery = registryScope
      ? registryQuery(
          {
            sponsor: paramValue(params, "sponsor"),
            status: paramValue(params, "status"),
            connection: paramValue(params, "connection"),
            vendor: paramValue(params, "vendor"),
            space: paramValue(params, "space"),
            q: paramValue(params, "q"),
          },
          {
            sponsorIds: people.map(({ id }) => id),
            memberSpaces,
          },
        )
      : undefined;
    const initialPage = await call(
      listAgents,
      parsedRegistryQuery
        ? registryApiInput(
            record.id,
            parsedRegistryQuery,
            cursor,
            resolvedRequestsCursor,
            resolvedRequestsCursor && !cursor ? 1 : 100,
          )
        : apiInput(
            record.id,
            agentsQuery(
              {
                status: params.getAll("status"),
                connection: params.getAll("connection"),
                vendor: params.getAll("vendor"),
                space: requestedSpaces,
                ...(params.has("q") ? { q: params.get("q") ?? "" } : {}),
                ...(params.has("sort")
                  ? { sort: params.get("sort") ?? "" }
                  : {}),
              },
              memberSpaces,
            ),
            cursor,
          ),
    );
    const viewerId = registryScope
      ? (record.person_id ?? "")
      : (record.person_id ?? viewer.userId);
    const [page, facts] = await Promise.all([
      parsedRegistryQuery && !cursor && !resolvedRequestsCursor
        ? withRegistryDisconnections(
            record.id,
            initialPage,
            parsedRegistryQuery,
          )
        : cursor &&
            parsedRegistryQuery &&
            !parsedRegistryQuery.connection &&
            initialPage.items.some(({ disconnected }) => disconnected)
          ? { ...initialPage, next_cursor: null }
          : initialPage,
      registryScope
        ? readRegistryFacts(record.id, initialPage)
        : readAgentPageFacts(record.id, initialPage.items, viewerId, {
            requests: true,
          }),
    ]);
    return Response.json(
      {
        page,
        facts,
        nowMs: Date.now(),
      },
      { headers: privateHeaders },
    );
  } catch (error) {
    return readFailure(error);
  }
}
