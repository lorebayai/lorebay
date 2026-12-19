import { listAgents } from "../../api/agents";
import { getNamespace } from "../../api/namespaces";
import { listSpaces } from "../../api/spaces";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import {
  personalFrameMode,
  visibleModeEntries,
} from "../../server/frame-counts";
import { readAllPeople } from "../../server/people-data";
import { getViewer } from "../../server/session";
import {
  agentsQuery,
  apiInput,
  isRegistryQueryNarrowed,
  registryApiInput,
  registryQuery,
  type AgentMemberSpace,
} from "../pages/agents-data";
import {
  countDisconnectedAgents,
  readAgentPageFacts,
} from "../pages/agents-enrichment";
import { emptyResponse, privateHeaders, readFailure } from "./response";

async function readMemberSpaces(
  namespace: string,
): Promise<AgentMemberSpace[]> {
  const spaces: AgentMemberSpace[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listSpaces, { namespace, limit: 100, cursor });
    spaces.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return spaces;
}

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
    const mode = personalFrameMode(discovery, {
      ...record,
      permissions: new Set(record.permissions),
    });
    const visible = visibleModeEntries(mode);
    if (visible && !visible.includes(requiredSurface))
      return emptyResponse(404);
    if (registryScope && record.kind === "personal") return emptyResponse(404);
    if (registryScope && !record.permissions.includes("manage_agents"))
      return emptyResponse(403);

    const requestedSpaces = params.getAll("space");
    const [memberSpaces, people] = await Promise.all([
      requestedSpaces.length
        ? readMemberSpaces(record.slug)
        : Promise.resolve([]),
      registryScope && params.has("sponsor")
        ? readAllPeople(record.slug)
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
    const page = await call(
      listAgents,
      parsedRegistryQuery
        ? registryApiInput(
            record.slug,
            parsedRegistryQuery,
            cursor,
            resolvedRequestsCursor,
            resolvedRequestsCursor && !cursor ? 1 : 100,
          )
        : apiInput(
            record.slug,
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
    const [facts, disconnectedCount] = await Promise.all([
      registryScope
        ? Promise.resolve(undefined)
        : readAgentPageFacts(record.slug, page.items, viewerId, {
            requests: true,
          }),
      parsedRegistryQuery && !cursor && !resolvedRequestsCursor
        ? countDisconnectedAgents(
            record.slug,
            page,
            isRegistryQueryNarrowed(parsedRegistryQuery),
          )
        : Promise.resolve(undefined),
    ]);
    return Response.json(
      {
        page,
        ...(facts ? { facts } : {}),
        ...(disconnectedCount !== undefined ? { disconnectedCount } : {}),
        nowMs: Date.now(),
      },
      { headers: privateHeaders },
    );
  } catch (error) {
    return readFailure(error);
  }
}
