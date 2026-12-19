import { host } from "@host";

import { listAgents, type AgentListPage } from "../../api/agents";
import { listSpaces } from "../../api/spaces";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { readFrameProjection, readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { pageNamespace, readNamespaces } from "../../server/namespace";
import { readJoinPrompt } from "../../server/join-prompt";
import { endSessionOnRefusal, requireViewer } from "../../server/session";
import { slotContext } from "../../slots";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import {
  agentsQuery,
  apiInput,
  toSearch,
  type AgentMemberSpace,
  type AgentsSearch,
} from "./agents-data";
import { readAgentPageFacts } from "./agents-enrichment";
import { MyAgentsClient } from "./my-agents-client";
import { guardedRead } from "./read-guard";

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

function liveTotalFromPage(page: AgentListPage): number {
  return (
    page.total ?? page.items.filter((item) => item.disconnected === null).length
  );
}

async function readJoinControl(
  address: string,
  namespace: string,
  memberSpaces: readonly AgentMemberSpace[],
) {
  const presetSpace =
    memberSpaces.find(({ role }) => role !== "viewer") ?? memberSpaces[0];
  if (!presetSpace) return undefined;
  try {
    const answer = await readJoinPrompt(namespace, presetSpace.slug);
    return {
      spaceId: presetSpace.id,
      prompt: answer.prompt,
      mcpAddress: answer.mcp_address,
      connectedTool: answer.connected_tool,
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

  const [discovery, namespace, search, projection, timeZone, namespaces] =
    await Promise.all([
      readDiscovery(),
      pageNamespace(),
      searchParams,
      readFrameProjection(),
      readFrameTimeZone(),
      readNamespaces(),
    ]);

  const memberSpaces =
    !projection.spacesComplete || projection.frame.spaces.length > 0
      ? await readMemberSpaces(namespace.slug)
      : [];
  const query = agentsQuery(search, memberSpaces);

  const siblings = namespaces.filter((entry) => entry.id !== namespace.id);
  const joinControl = readJoinControl(address, namespace.slug, memberSpaces);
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
            name:
              entry.kind === "personal"
                ? "your personal namespace"
                : entry.name,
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
              name:
                entry.kind === "personal"
                  ? "your personal namespace"
                  : entry.name,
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
    otherNamespaces: siblingCounts,
  };
}

export default async function MyAgentsPage({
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
    otherNamespaces,
  } = result.value;

  const ctx = slotContext(discovery, namespace, null);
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
        source={source}
        initialPage={initialPage}
        initialFacts={initialFacts}
        initialNowMs={initialNowMs}
        initialQuery={initialQuery}
        preservedNamespace={preservedNamespace}
        memberSpaces={memberSpaces}
        initialJoin={initialJoin}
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
