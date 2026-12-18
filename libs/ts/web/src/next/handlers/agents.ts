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
import { getViewer } from "../../server/session";
import {
  agentsQuery,
  apiInput,
  type AgentMemberSpace,
} from "../pages/agents-data";
import { readAgentPageFacts } from "../pages/agents-enrichment";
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

export async function GET(request: Request): Promise<Response> {
  try {
    const viewer = await getViewer();
    if (!viewer) return emptyResponse(401);
    const params = new URL(request.url).searchParams;
    if (params.getAll("namespace").length > 1) return emptyResponse(400);
    const namespace = liveSlug.safeParse(params.get("namespace"));
    if (!namespace.success) return emptyResponse(400);

    const discovery = await readDiscovery();
    if (!isReleased("my_agents", new Set(discovery.surfaces)))
      return emptyResponse(404);
    const record = await call(getNamespace, { namespace: namespace.data });
    const mode = personalFrameMode(discovery, {
      ...record,
      permissions: new Set(record.permissions),
    });
    const visible = visibleModeEntries(mode);
    if (visible && !visible.includes("my_agents")) return emptyResponse(404);

    const requestedSpaces = params.getAll("space");
    const memberSpaces = requestedSpaces.length
      ? await readMemberSpaces(record.slug)
      : [];
    const search: Record<string, string | string[]> = {
      status: params.getAll("status"),
      connection: params.getAll("connection"),
      vendor: params.getAll("vendor"),
      space: requestedSpaces,
      ...(params.has("q") ? { q: params.get("q") ?? "" } : {}),
      ...(params.has("sort") ? { sort: params.get("sort") ?? "" } : {}),
    };
    const cursor = params.get("cursor")?.trim() || undefined;
    const page = await call(
      listAgents,
      apiInput(record.slug, agentsQuery(search, memberSpaces), cursor),
    );
    const viewerId = record.person_id ?? viewer.userId;
    const facts = await readAgentPageFacts(record.slug, page.items, viewerId);
    return Response.json(
      { page, facts, nowMs: Date.now() },
      { headers: privateHeaders },
    );
  } catch (error) {
    return readFailure(error);
  }
}
