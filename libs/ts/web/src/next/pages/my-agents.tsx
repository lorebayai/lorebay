import { host } from "@host";
import type { Translate } from "@lorebay/ui/messages";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { listAgents, listSignIns, type AgentListPage } from "../../api/agents";
import { joinPromptTool } from "../../api/space-settings";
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
import {
  readInitialAccountJoin,
  readInitialJoin,
} from "../../server/join-prompt";
import { readMyAgentsReturned } from "../../server/my-agents-returned";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import { slotContext } from "../../slots";
import { namespaceName } from "../../shell/namespace-name";
import { oauthToolLabel } from "../../shell/oauth-tool-words";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import LinkNoticePage from "./link-notice";
import {
  agentsQuery,
  apiInput,
  defaultJoinSpace,
  toSearch,
  type AgentMemberSpace,
  type AgentsSearch,
} from "./agents-data";
import { readConnect } from "./connect-ai-data";
import { readAgentPageFacts } from "./agents-enrichment";
import { MyAgentsClient } from "./my-agents-client";
import { guardedRead } from "./read-guard";

export const generateMetadata = pageTitleMetadata("my_agents");

async function readUnjoinedTools(namespace: string, t: Translate) {
  const tools: { id: string; name: string; state: "live" | "unused" }[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listSignIns, { namespace, cursor });
    for (const signIn of page.items) {
      if (
        signIn.state !== "disconnected" &&
        !signIn.agents.some((agent) => !agent.ended_at)
      ) {
        tools.push({
          id: signIn.id,
          name: oauthToolLabel(signIn.tool, t),
          state: signIn.state,
        });
      }
    }
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return tools;
}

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
  orgJoin: boolean,
) {
  const presetSpace = defaultJoinSpace(memberSpaces, connectSpaceId);
  if (!presetSpace)
    return orgJoin ? readInitialAccountJoin(address, namespace) : undefined;
  return readInitialJoin(address, namespace, presetSpace.id);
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
      ? await readAllSpaces(namespace.id)
      : [];
  const query = agentsQuery(search, memberSpaces);

  const siblings = namespaces.filter((entry) => entry.id !== namespace.id);
  const preservedNamespace =
    typeof search.namespace === "string" && search.namespace.trim()
      ? search.namespace.trim()
      : undefined;
  const connectParam =
    typeof search.connect === "string" ? search.connect : undefined;
  const connectSpaceId =
    connectParam && connectParam !== "1" ? connectParam : undefined;
  const toolParsed =
    typeof search.tool === "string"
      ? joinPromptTool.safeParse(search.tool)
      : undefined;
  const initialTool = toolParsed?.success ? toolParsed.data : undefined;
  const joinControl = readJoinControl(
    address,
    namespace.id,
    memberSpaces,
    connectSpaceId,
    discovery.capabilities.org_join_prompt,
  );
  const showReturned =
    isReleased("figures", projection.frame.released) &&
    isReleased("returned_failed", projection.frame.released);
  const returnedRead = showReturned
    ? readMyAgentsReturned(namespace.id).then(
        (records) => ({ kind: "ready" as const, records }),
        (error: unknown) => {
          endSessionOnRefusal(error, address);
          return { kind: "failed" as const };
        },
      )
    : Promise.resolve(undefined);
  const [
    initialPage,
    siblingCounts,
    initialJoin,
    returnedAndFailed,
    unjoinedTools,
  ] = await Promise.all([
    call(listAgents, apiInput(namespace.id, query)),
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
    returnedRead,
    readUnjoinedTools(namespace.id, t),
  ]);

  const joinPreservedNamespace = preservedNamespace;
  // A space they may join comes before one of their own.
  const openSpaces =
    memberSpaces.length === 0 &&
    namespace.kind !== "personal" &&
    isReleased("namespace_page", projection.frame.released) &&
    // Of the spaces a person isn't in, only those they may join carry counts.
    (await readSpaceDirectory(namespace.slug)).some(
      (space) => "counts" in space,
    );
  let connect: Awaited<ReturnType<typeof readConnect>> | undefined;
  if (!initialPage.items.length && !initialPage.total) {
    const filtered =
      query.status.length ||
      query.connection.length ||
      query.vendor.length ||
      query.space.length ||
      query.q.trim();
    // The total excludes disconnected agents, which still appear in an unfiltered list.
    const unfiltered = filtered
      ? await call(listAgents, {
          namespace: namespace.id,
          all: false,
          limit: 1,
        })
      : initialPage;
    if (!unfiltered.items.length && !unfiltered.total)
      connect = await readConnect(address, namespace);
  }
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
    source: `${namespace.id}?${toSearch(query, joinPreservedNamespace).toString()}`,
    memberSpaces,
    initialJoin,
    initialTool,
    connect,
    openSpaces,
    returnedAndFailed,
    unjoinedTools,
    openConnect:
      initialJoin !== undefined &&
      (connectParam === "1" || initialJoin.spaceId === connectSpaceId),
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
    const t = await getTranslations();
    return (
      <AddressStateView
        state="error"
        detail={result.detail ?? t("web.agents.myAgents.loadError")}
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
    initialTool,
    connect,
    openSpaces,
    returnedAndFailed,
    unjoinedTools,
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
        unjoinedTools={unjoinedTools}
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
        initialTool={initialTool}
        connect={connect}
        openConnect={openConnect}
        openSpaces={openSpaces}
        returnedAndFailed={returnedAndFailed}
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
  [
    "web.agentPages",
    "agents",
    "web.connectAi",
    "ui.files",
    "ui.goals",
    "ui.spaces",
    "web.requestReview",
    "web.requestProjection",
    "web.requestMove",
    "requests",
    "ui.widgets",
  ],
  MyAgentsPage,
);
