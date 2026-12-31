"use client";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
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
import {
  basedRouteHref,
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { settingsCompactViewport } from "../../shell/settings-frame";
import { SettingsSection } from "../../shell/settings-section";
import { useAppRefresh } from "../../shell/navigation";
import { AgentsRegistryView } from "../../views/agents/agents-registry/agents-registry-view";
import {
  registryAgeMinutes,
  type RegistryFilters,
  type RegistryStatusDetail,
} from "../../views/agents/agents-registry/model";
import {
  agentStatusTask,
  pastRequest,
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
  activePeopleCount,
  joinSpaceId,
  initialNowMs,
  people,
  spaces,
  agentRegistryTop,
  membersAction,
  membersWaiting,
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
  activePeopleCount: number;
  joinSpaceId?: string;
  initialNowMs: number;
  people: readonly SponsorPerson[];
  spaces: readonly RegistrySpaceOption[];
  agentRegistryTop?: ReactNode;
  membersAction?: ReactNode;
  membersWaiting?: ReactNode;
  agentRegistryRowEnd?: Readonly<Record<string, ReactNode>>;
}) {
  const t = useTranslations();
  const frame = useContext(FrameContext);
  const router = useRouter();
  const refresh = useAppRefresh();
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
    namespace: namespace.id,
    query,
    webBase,
    all: true,
  });
  const disconnect = useRegistryDisconnect({
    namespaceId: namespace.id,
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

  const [knownVendors, setKnownVendors] = useState<Set<string>>(
    () =>
      new Set([
        ...Object.entries(initialPage.counts?.vendor ?? {}).flatMap(
          ([code, count]) => (count > 0 ? [code] : []),
        ),
        ...initialPage.items.flatMap(({ vendor }) =>
          vendor.code ? [vendor.code] : [],
        ),
      ]),
  );
  if (
    roster.items.some(
      ({ vendor }) => vendor.code && !knownVendors.has(vendor.code),
    )
  ) {
    const next = new Set(knownVendors);
    for (const { vendor } of roster.items) {
      if (vendor.code) next.add(vendor.code);
    }
    setKnownVendors(next);
  }

  const rows = roster.items.map((item) =>
    registryRow(item, { viewerId, facts: roster.facts, t, peopleById }),
  );
  const statusDetails = Object.fromEntries(
    roster.items.flatMap((item): [string, RegistryStatusDetail][] => {
      const who = item.waiting_on_name ?? undefined;
      const blockingTask =
        item.status === "blocked"
          ? agentStatusTask(item, namespace.slug, webBase)
          : undefined;
      const since =
        item.status === "quiet" && item.last_write_at
          ? registryAgeMinutes(item.last_write_at, roster.nowMs)
          : undefined;
      if (!who && !blockingTask && since === undefined) return [];
      return [[item.id, { who, blockingTask, since }]];
    }),
  );
  const format = useFormats();
  const choices = registryPageChoices({
    counts: roster.counts,
    items: roster.items,
    knownSponsors,
    knownVendors,
    peopleById,
    spaces,
    query: shown,
    compare: format.compare,
    t,
  });
  const filters: RegistryFilters = {
    ...(shown.sponsor ? { sponsor: shown.sponsor } : {}),
    ...(shown.vendor ? { vendor: shown.vendor } : {}),
    ...(shown.space ? { space: shown.space } : {}),
    ...(shown.status ? { status: shown.status } : {}),
    ...(shown.connection ? { connection: shown.connection } : {}),
  };

  const navigation: RouteNavigation = {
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
  };
  const namespaceQuery = new URLSearchParams({ namespace: namespace.slug });
  const myAgentsHref = routeIsVisible(navigation, "my_agents")
    ? basedRouteHref(webBase, "my_agents")
    : undefined;
  const joinQuery = new URLSearchParams(namespaceQuery);
  const joinSpace = joinSpaceId;
  if (joinSpace) joinQuery.set("connect", joinSpace);
  return (
    <AgentsRegistryView
      renderFrame={(body, headerAction) => (
        <SettingsSection
          width="list"
          title={t("web.agents.registry.sectionTitle")}
          headerAction={headerAction}
        >
          {body}
        </SettingsSection>
      )}
      activePeopleCount={activePeopleCount}
      onOpenAgent={
        routeIsVisible(navigation, "agent")
          ? (id) => {
              const href = basedRouteHref(webBase, "agent", { name: id });
              if (href) navigation.onNavigate?.(`${href}?${namespaceQuery}`);
            }
          : undefined
      }
      namespace={namespace}
      viewerId={viewerId}
      phone={phone}
      asOf={roster.nowMs}
      statusDetails={statusDetails}
      pastRequests={roster.resolvedRequests?.items.map((item) =>
        pastRequest(t, item),
      )}
      pastRequestsContinuation={{
        kind: roster.resolvedRequestsContinuationKind,
        onLoadMore: () => void roster.loadMoreResolvedRequests(),
      }}
      availability={roster.offline ? "stale" : "ready"}
      onRetry={() => {
        void roster.reloadFirstPage().catch(refresh);
      }}
      result={{
        items: rows,
        page: {
          total: roster.total,
          choices,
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
      membersAction={membersAction}
      membersWaiting={membersWaiting}
      bringInHref={myAgentsHref ? `${myAgentsHref}?${joinQuery}` : undefined}
      agentRegistryRowEnd={agentRegistryRowEnd}
      navigation={navigation}
    />
  );
}
