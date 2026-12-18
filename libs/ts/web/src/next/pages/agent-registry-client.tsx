"use client";

import { useMedia } from "@lorebay/ui/goal-live-road";
import { useRouter } from "next/navigation";
import { useContext, useState, type ReactNode } from "react";

import type {
  AgentConnectionCode,
  AgentListPage,
  AgentStatusCode,
  AgentVendorCode,
} from "../../api/agents";
import type { Person } from "../../api/people";
import { FrameContext } from "../../shell/frame-context";
import { basedRouteHref } from "../../shell/route-navigation";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";
import { AgentsRegistryView } from "../../views/agents/agents-registry/agents-registry-view";
import type {
  RegistryFilters,
  RegistryStatusDetail,
} from "../../views/agents/agents-registry/model";
import {
  pastRequest,
  registryCountsFromPage,
  registryPageChoices,
  registryRow,
  toRegistrySearch,
  type AgentMemberSpace,
  type AgentPageFacts,
  type RegistryQuery,
} from "./agents-data";
import { useAddressQuery } from "./use-address-query";
import { useRegistryDisconnect } from "./use-agent-disconnect";
import { useAgentRoster } from "./use-agent-roster";

type SponsorPerson = Pick<Person, "id" | "name">;
type RegistrySpaceOption = Pick<AgentMemberSpace, "id" | "slug" | "name">;

export function AgentRegistryClient({
  namespace,
  viewerId,
  released,
  restrictedTo,
  permissions,
  webBase,
  query,
  initialPage,
  initialFacts,
  initialNowMs,
  people,
  spaces,
  agentRegistryTop,
  agentRegistryRowEnd,
}: {
  namespace: { id: string; slug: string; name: string };
  viewerId: string;
  released: readonly string[];
  restrictedTo: readonly string[] | null;
  permissions: readonly string[];
  webBase: string;
  query: RegistryQuery;
  initialPage: AgentListPage;
  initialFacts: AgentPageFacts;
  initialNowMs: number;
  people: readonly SponsorPerson[];
  spaces: readonly RegistrySpaceOption[];
  agentRegistryTop?: ReactNode;
  agentRegistryRowEnd?: Readonly<Record<string, ReactNode>>;
}) {
  const frame = useContext(FrameContext);
  const router = useRouter();
  const phone = useMedia(settingsCompactViewport);
  const [shown, changeQuery] = useAddressQuery(query, (next) =>
    toRegistrySearch(next),
  );
  const source = `${namespace.id}:${toRegistrySearch(query).toString()}`;
  const roster = useAgentRoster({
    source,
    initialPage,
    initialFacts,
    initialNowMs,
    namespace: namespace.slug,
    query: shown,
    webBase,
    all: true,
  });
  const disconnect = useRegistryDisconnect({
    namespaceSlug: namespace.slug,
    viewerId,
    reloadRoster: roster.reloadFirstPage,
  });

  const peopleById = new Map(people.map((person) => [person.id, person]));
  const [knownSponsors, setKnownSponsors] = useState<Map<string, string>>(
    () =>
      new Map(
        initialPage.items.flatMap(({ sponsor, sponsor_name }) => {
          const name = peopleById.get(sponsor)?.name.trim() || sponsor_name;
          return name ? [[sponsor, name]] : [];
        }),
      ),
  );
  if (
    roster.items.some(({ sponsor, sponsor_name }) => {
      const name = peopleById.get(sponsor)?.name.trim() || sponsor_name;
      return Boolean(name && !knownSponsors.has(sponsor));
    })
  ) {
    const next = new Map(knownSponsors);
    for (const { sponsor, sponsor_name } of roster.items) {
      const name = peopleById.get(sponsor)?.name.trim() || sponsor_name;
      if (name) next.set(sponsor, name);
    }
    setKnownSponsors(next);
  }

  const rows = roster.items.map((item) =>
    registryRow(item, { viewerId, facts: roster.facts, peopleById }),
  );
  const statusDetails = Object.fromEntries(
    roster.items.flatMap((item): [string, RegistryStatusDetail][] =>
      item.waiting_on_name ? [[item.id, { who: item.waiting_on_name }]] : [],
    ),
  );
  const choices = registryPageChoices({
    counts: roster.counts,
    items: roster.items,
    knownSponsors,
    peopleById,
    spaces,
    query: shown,
  });
  const filters: RegistryFilters = {
    ...(shown.sponsor ? { sponsor: shown.sponsor } : {}),
    ...(shown.vendor ? { vendor: shown.vendor } : {}),
    ...(shown.space ? { space: shown.space } : {}),
    ...(shown.status ? { status: shown.status } : {}),
    ...(shown.connection ? { connection: shown.connection } : {}),
  };

  return (
    <SettingsSection title="Agents">
      <AgentsRegistryView
        namespace={{ id: namespace.id, name: namespace.name }}
        viewerId={viewerId}
        phone={phone}
        asOf={roster.nowMs}
        statusDetails={statusDetails}
        pastRequests={roster.resolvedRequests?.items.map(pastRequest)}
        availability={roster.offline ? "stale" : "ready"}
        onRetry={() => {
          void roster.reloadFirstPage().catch(() => {
            router.refresh();
          });
        }}
        result={{
          items: rows,
          page: {
            total: roster.total,
            choices,
            counts: registryCountsFromPage(roster.counts),
            continuation: {
              kind: roster.continuationKind,
              onLoadMore: () => void roster.loadMore(),
            },
          },
        }}
        query={shown.q}
        onQueryChange={(q) => {
          changeQuery({ q });
        }}
        filters={filters}
        onFiltersChange={(next) => {
          changeQuery({
            sponsor: next.sponsor,
            vendor: next.vendor as AgentVendorCode | undefined,
            space: next.space,
            status: next.status as AgentStatusCode | undefined,
            connection: next.connection as AgentConnectionCode | undefined,
          });
        }}
        disconnect={disconnect}
        agentRegistryTop={agentRegistryTop}
        agentRegistryRowEnd={agentRegistryRowEnd}
        navigation={{
          namespace: namespace.slug,
          released: new Set(released),
          restrictedTo,
          permissions: new Set(permissions),
          spaces:
            frame?.frame.spaces ??
            spaces.flatMap(({ id, slug, name }) => {
              const href = basedRouteHref(webBase, "space", {
                namespace: namespace.slug,
                space: slug,
              });
              return href ? [{ id, name, href }] : [];
            }),
          pageRoutes: frame?.frame.pageRoutes,
          onNavigate: (href) => {
            if (frame?.frame.onNavigate) frame.frame.onNavigate(href);
            else router.push(href);
          },
        }}
      />
    </SettingsSection>
  );
}
