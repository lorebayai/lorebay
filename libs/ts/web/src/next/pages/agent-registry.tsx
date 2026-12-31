import { host } from "@host";
import { notFound } from "next/navigation";
import { getLocale, getTranslations } from "next-intl/server";
import { pageTitleMetadata } from "../page-metadata";

import { listAgents } from "../../api/agents";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readDiscovery } from "../../server/discovery";
import { readAllSpaces } from "../../server/frame";
import { frameAvailability } from "../../server/frame-counts";
import { gate } from "../../server/gate";
import { pageNamespace } from "../../server/namespace";
import { readAllPeople } from "../../server/people-data";
import { SettingsReadFailure } from "../../shell/settings-section";
import { filled, slotContext } from "../../slots";
import { DrawnNamespace } from "../layouts/current-namespace";
import { withAreas } from "../messages";
import { AgentRegistryClient } from "./agent-registry-client";
import {
  defaultJoinSpace,
  registryApiInput,
  registryQuery,
} from "./agents-data";
import {
  readRegistryFacts,
  withRegistryDisconnections,
} from "./agents-enrichment";
import LinkNoticePage from "./link-notice";
import type { Search } from "./query-values";
import { guardedRead } from "./read-guard";

export const generateMetadata = pageTitleMetadata("agent_registry");

async function loadRegistry(address: string, search: Search) {
  return guardedRead(address, async () => {
    const access = await gate("agent_registry");
    if (access.kind === "notice") return { kind: "notice" } as const;

    const [namespace, discovery] = await Promise.all([
      pageNamespace(),
      readDiscovery(),
    ]);
    if (
      namespace.kind === "personal" ||
      !namespace.permissions.has("manage_agents")
    ) {
      return { kind: "forbidden" } as const;
    }

    const [people, memberSpaces] = await Promise.all([
      readAllPeople(namespace.id),
      readAllSpaces(namespace.id),
    ]);
    const query = registryQuery(search, {
      sponsorIds: people.map(({ id }) => id),
      memberSpaces,
    });
    const initialPage = await call(
      listAgents,
      registryApiInput(namespace.id, query),
    );
    const [page, facts] = await Promise.all([
      withRegistryDisconnections(namespace.id, initialPage, query),
      readRegistryFacts(namespace.id, initialPage),
    ]);
    const nowMs = Date.now();
    const viewerId = namespace.person_id ?? "";
    const locale = await getLocale();
    const { released, restrictedTo } = frameAvailability(
      discovery,
      namespace,
      locale,
    );
    const ctx = slotContext(discovery, namespace, null, locale);
    const top = host.slots.agentRegistryTop?.(ctx);
    const agentRegistryRowEnd = Object.fromEntries(
      page.items.flatMap(({ id, name }) => {
        const end = host.slots.agentRegistryRowEnd?.(ctx, { id, name });
        return filled(end) ? [[id, end]] : [];
      }),
    );

    return {
      kind: "ready",
      namespace,
      viewerId,
      released: [...released],
      restrictedTo,
      permissions: [...namespace.permissions],
      query,
      page,
      facts,
      joinSpaceId:
        defaultJoinSpace(memberSpaces)?.id ??
        (discovery.capabilities.org_join_prompt ? namespace.id : undefined),
      activePeopleCount: people.filter(({ removed_at }) => !removed_at).length,
      nowMs,
      people: people.map(({ id, name }) => ({ id, name })),
      spaces: memberSpaces.map(({ id, slug, name }) => ({ id, slug, name })),
      agentRegistryTop: filled(top) ? top : undefined,
      membersAction: host.slots.membersAction?.(ctx),
      membersWaiting: host.slots.membersWaiting?.(ctx),
      agentRegistryRowEnd,
    } as const;
  });
}

async function AgentRegistryPage({
  searchParams,
}: {
  searchParams: Promise<Search>;
}) {
  const address = await requestAddress();
  const full = new URL(address, host.bases.web);
  const search = await searchParams;
  const result = await loadRegistry(address, search);

  if (result.kind === "failed") {
    const t = await getTranslations();
    return (
      <SettingsReadFailure
        detail={result.detail}
        retryHref={full.href}
        sectionTitle={t("web.agents.registry.sectionTitle")}
      />
    );
  }
  if (result.value.kind === "notice") return <LinkNoticePage />;
  if (result.value.kind === "forbidden") notFound();

  const data = result.value;
  return (
    <>
      <DrawnNamespace id={data.namespace.id} address={address} />
      <AgentRegistryClient
        namespace={{
          id: data.namespace.id,
          slug: data.namespace.slug,
          name: data.namespace.name,
        }}
        viewerId={data.viewerId}
        released={data.released}
        restrictedTo={data.restrictedTo}
        permissions={data.permissions}
        webBase={host.bases.web}
        query={data.query}
        initialPage={data.page}
        initialFacts={data.facts}
        activePeopleCount={data.activePeopleCount}
        joinSpaceId={data.joinSpaceId}
        initialNowMs={data.nowMs}
        people={data.people}
        spaces={data.spaces}
        agentRegistryTop={data.agentRegistryTop}
        membersAction={data.membersAction}
        membersWaiting={data.membersWaiting}
        agentRegistryRowEnd={
          Object.keys(data.agentRegistryRowEnd).length > 0
            ? data.agentRegistryRowEnd
            : undefined
        }
      />
    </>
  );
}

export default withAreas(
  ["web.agentPages", "agents", "web.requests", "ui.widgets"],
  AgentRegistryPage,
);
