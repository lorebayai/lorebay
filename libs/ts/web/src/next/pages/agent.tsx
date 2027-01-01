import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { getAgent } from "../../api/agents";
import { decodeSegment } from "../../routes/web-address";
import { readAllSpaces } from "../../server/frame";
import { basedRouteHref, viewStateKey } from "../../shell/route-navigation";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { requireViewer } from "../../server/session";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import AgentClient from "./agent-client";
import { AgentPanelFailure } from "./agent-panel-error";
import { type AgentsSearch } from "./agents-data";
import { readAgentPageFacts } from "./agents-enrichment";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";

export const generateMetadata = pageTitleMetadata("agent");

export type AgentParams = { name: string };
export type AgentLayout = "page" | "panel";

async function readAgentPage(
  address: string,
  params: Promise<AgentParams>,
  searchParams?: Promise<AgentsSearch>,
) {
  const access = await gate("agent");
  if (access.kind === "notice") return { kind: "notice" } as const;
  const viewer = access.viewer ?? (await requireViewer(address));

  const [{ name }, search, discovery, namespace] = await Promise.all([
    params,
    searchParams ?? Promise.resolve<AgentsSearch>({}),
    readDiscovery(),
    pageNamespace(),
  ]);

  if (Array.isArray(search.namespace)) {
    notFound();
  }
  const preservedNamespace =
    typeof search.namespace === "string" && search.namespace.trim()
      ? search.namespace.trim()
      : undefined;

  const detail = await call(getAgent, {
    namespace: namespace.id,
    // Route params arrive percent-encoded, and the API client encodes them again.
    agent: decodeSegment(name),
  });
  const viewerId = namespace.person_id ?? viewer.userId;
  const [facts, spaces] = await Promise.all([
    readAgentPageFacts(namespace.id, [detail], viewerId, { failedTasks: true }),
    readAllSpaces(namespace.id),
  ]);

  return {
    kind: "ready" as const,
    discovery,
    namespace,
    viewerId,
    preservedNamespace,
    detail,
    facts,
    /** Spaces whose members the reader manages. */
    managedSpaceIds: spaces
      .filter(({ role }) => role === "admin" || role === "owner")
      .map(({ id }) => id),
    // Where a disconnected agent comes back: a space the reader may write in.
    rejoinSpaceId: spaces.find(({ role }) => role !== "viewer")?.id,
    nowMs: Date.now(),
    askToDisconnect:
      search.action === "disconnect" && typeof search.sign_in === "string"
        ? search.sign_in
        : undefined,
  };
}

/** Shared server loader for `/agents/[name]` as a full page or `@panel` overlay. */
export async function AgentRoute({
  params,
  searchParams,
  layout = "page",
}: {
  params: Promise<AgentParams>;
  searchParams?: Promise<AgentsSearch>;
  layout?: AgentLayout;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, () =>
    readAgentPage(address, params, searchParams),
  );

  if (result.kind === "failed") {
    if (layout === "panel") {
      return <AgentPanelFailure detail={result.detail} />;
    }
    const base = new URL(host.bases.web);
    const { pathname, search } = new URL(address, base);
    const retryHref = new URL(pathname + search, base.origin).href;
    const t = await getTranslations();
    return (
      <AddressStateView
        state="error"
        detail={result.detail ?? t("web.agentPages.agent.loadError")}
        retryHref={retryHref}
      />
    );
  }

  if (result.value.kind === "notice") {
    if (layout === "panel") notFound();
    return <LinkNoticePage />;
  }

  const {
    discovery,
    namespace,
    viewerId,
    preservedNamespace,
    detail,
    facts,
    managedSpaceIds,
    rejoinSpaceId,
    nowMs,
    askToDisconnect,
  } = result.value;

  const agentViewLines = host.slots.agentViewLines?.(
    slotContext(discovery, namespace, null, await getLocale()),
    { id: detail.id, name: detail.name },
  );

  return (
    <>
      {layout === "page" && (
        <DrawnNamespace id={namespace.id} address={address} />
      )}
      <AgentClient
        key={viewStateKey(namespace.id, detail.id)}
        layout={layout}
        namespace={{
          id: namespace.id,
          slug: namespace.slug,
          name: namespace.name,
        }}
        permissions={[...namespace.permissions]}
        viewerId={viewerId}
        preservedNamespace={preservedNamespace}
        detail={detail}
        facts={facts}
        managedSpaceIds={managedSpaceIds}
        rejoinSpaceId={rejoinSpaceId}
        nowMs={nowMs}
        backHref={basedRouteHref(host.bases.web, "my_agents")}
        agentViewLines={agentViewLines}
        askToDisconnect={askToDisconnect}
      />
    </>
  );
}

function AgentPage({
  params,
  searchParams,
}: {
  params: Promise<AgentParams>;
  searchParams?: Promise<AgentsSearch>;
}) {
  return (
    <AgentRoute params={params} searchParams={searchParams} layout="page" />
  );
}

export default withAreas(
  ["web.agentPages", "agents", "web.connectAi", "requests", "ui.widgets"],
  AgentPage,
);
