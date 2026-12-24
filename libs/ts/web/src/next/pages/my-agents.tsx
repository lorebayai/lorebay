import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";

import { listAgents, type AgentListPage } from "../../api/agents";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { getConfig } from "../../server/config";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import {
  readAllSpaces,
  readFrameProjection,
  readFrameTimeZone,
  readSpaceDirectory,
} from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace, readNamespaces } from "../../server/namespace";
import { readJoinPrompt } from "../../server/join-prompt";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import { slotContext } from "../../slots";
import { namespaceName } from "../../shell/namespace-name";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import {
  agentsQuery,
  apiInput,
  toSearch,
  type AgentMemberSpace,
  type AgentsSearch,
} from "./agents-data";
import { readConnect } from "./connect-ai-data";
import { readAgentPageFacts } from "./agents-enrichment";
import { MyAgentsClient } from "./my-agents-client";
import { guardedRead } from "./read-guard";

function liveTotalFromPage(page: AgentListPage): number {
  return (
    page.total ?? page.items.filter((item) => item.disconnected === null).length
  );
}

async function readJoinControl(
  address: string,
  namespace: string,
  memberSpaces: readonly AgentMemberSpace[],
  connectSpaceId: AgentsSearch["connect"],
) {
  const writable = memberSpaces.filter(({ role }) => role !== "viewer");
  const presetSpace =
    writable.find(({ id }) => id === connectSpaceId) ??
    writable[0] ??
    memberSpaces[0];
  if (!presetSpace) return undefined;
  try {
    const answer = await readJoinPrompt(namespace, presetSpace.id);
    if (answer.space.id !== presetSpace.id) return undefined;
    return {
      spaceId: presetSpace.id,
      prompt: answer.prompt,
      mcpAddress: answer.mcp_address,
      connectedTool: answer.connected_tool,
      pluginRequest: answer.plugin_request,
    };
  } catch (error) {
    endSessionOnRefusal(error, address);
    return undefined;
  }
}

async function readMyAgents(
  address: string,
  searchParams: Promise<AgentsSearch>,
) {
  const access = await gate("my_agents");
  if (access.kind === "notice") return { kind: "notice" } as const;
  const viewer = access.viewer ?? (await requireViewer(address));

  const [discovery, namespace, search, projection, timeZone, namespaces, t] =
    await Promise.all([
      readDiscovery(),
      pageNamespace(),
      searchParams,
      readFrameProjection(),
      readFrameTimeZone(),
      readNamespaces(),
      getTranslations(),
    ]);

  const memberSpaces =
    !projection.spacesComplete || projection.frame.spaces.length > 0
      ? await readAllSpaces(namespace.slug)
      : [];
  const query = agentsQuery(search, memberSpaces);

  const siblings = namespaces.filter((entry) => entry.id !== namespace.id);
  const joinControl = readJoinControl(
    address,
    namespace.slug,
    memberSpaces,
    search.connect,
  );
  const [initialPage, siblingCounts, initialJoin] = await Promise.all([
    call(listAgents, apiInput(namespace.slug, query)),
    Promise.all(
      siblings.map(async (entry) => {
        try {
          const page = await call(listAgents, {
            namespace: entry.slug,
            limit: 1,
          });
          return {
            slug: entry.slug,
            name: namespaceName(t, entry),
            count: liveTotalFromPage(page),
          };
        } catch (error) {
          endSessionOnRefusal(error, address);
          if (
            error instanceof WebApiError &&
            error.kind === "problem" &&
            (error.status === 403 || error.status === 404)
          ) {
            return {
              slug: entry.slug,
              name: namespaceName(t, entry),
              count: 0,
            };
          }
          throw error;
        }
      }),
    ),
    joinControl,
  ]);

  const preservedNamespace =
    typeof search.namespace === "string" && search.namespace.trim()
      ? search.namespace.trim()
      : undefined;
  // A space they may join comes before one of their own.
  const openSpaces =
    memberSpaces.length === 0 &&
    namespace.kind !== "personal" &&
    isReleased("namespace_page", projection.frame.released) &&
    // Of the spaces a person isn't in, only those they may join carry counts.
    (await readSpaceDirectory(namespace.slug)).some(
      (space) => "counts" in space,
    );
  // Only a person in no space is offered it here; the rest have the setup card.
  const connect =
    memberSpaces.length === 0 && initialPage.items.length === 0
      ? await readConnect(address, namespace)
      : undefined;
  const viewerId = namespace.person_id ?? viewer.userId;
  const initialFacts = await readAgentPageFacts(
    namespace.slug,
    initialPage.items,
    viewerId,
    { requests: true },
  );

  return {
    kind: "ready" as const,
    discovery,
    namespace,
    viewerId,
    username: projection.frame.viewer.username,
    timeZone,
    initialPage,
    initialFacts,
    initialNowMs: Date.now(),
    initialQuery: query,
    preservedNamespace,
    source: `${namespace.id}?${toSearch(query, preservedNamespace).toString()}`,
    memberSpaces,
    initialJoin,
    connect,
    openSpaces,
    openConnect:
      initialJoin !== undefined && initialJoin.spaceId === search.connect,
    otherNamespaces: siblingCounts,
  };
}

async function MyAgentsPage({
  searchParams,
}: {
  searchParams: Promise<AgentsSearch>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, () =>
    readMyAgents(address, searchParams),
  );

  if (result.kind === "failed") {
    const base = new URL(host.bases.web);
    const { pathname, search } = new URL(address, base);
    return (
      <AddressStateView
        state="error"
        detail={result.detail ?? "My agents couldn’t load."}
        retryHref={new URL(pathname + search, base.origin).href}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const {
    discovery,
    namespace,
    viewerId,
    username,
    timeZone,
    initialPage,
    initialFacts,
    initialNowMs,
    initialQuery,
    preservedNamespace,
    source,
    memberSpaces,
    initialJoin,
    connect,
    openSpaces,
    openConnect,
    otherNamespaces,
  } = result.value;

  const ctx = slotContext(discovery, namespace, null, await getLocale());
  const refusalEntries: [string, React.ReactNode][] = [];
  if (host.slots.agentRefusalEnd) {
    for (const item of initialPage.items) {
      if (item.refusal) {
        refusalEntries.push([
          item.id,
          host.slots.agentRefusalEnd(ctx, { id: item.id, name: item.name }),
        ]);
      }
    }
  }

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <MyAgentsClient
        namespace={{
          id: namespace.id,
          slug: namespace.slug,
          name: namespace.name,
          kind: namespace.kind,
        }}
        viewerId={viewerId}
        username={username}
        timeZone={timeZone}
        webBase={host.bases.web}
        connectCheck={getConfig().connect}
        source={source}
        initialPage={initialPage}
        initialFacts={initialFacts}
        initialNowMs={initialNowMs}
        initialQuery={initialQuery}
        preservedNamespace={preservedNamespace}
        memberSpaces={memberSpaces}
        initialJoin={initialJoin}
        connect={connect}
        openConnect={openConnect}
        openSpaces={openSpaces}
        otherNamespaces={otherNamespaces}
        permissions={[...namespace.permissions]}
        myAgentsBand={host.slots.myAgentsBand?.(ctx)}
        myAgentsSetupLine={host.slots.myAgentsSetupLine?.(ctx)}
        setupCardLine={host.slots.setupCardLine?.(ctx)}
        agentRefusalEnd={
          refusalEntries.length ? Object.fromEntries(refusalEntries) : undefined
        }
      />
    </>
  );
}

export default withAreas(
  ["agents", "catchUp", "files", "goals", "requests", "spaces", "widgets"],
  MyAgentsPage,
);
