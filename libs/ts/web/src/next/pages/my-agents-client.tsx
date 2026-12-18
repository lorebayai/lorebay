"use client";

import { useRouter } from "next/navigation";
import {
  startTransition,
  useContext,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type { AgentListPage } from "../../api/agents";
import { isReleased } from "../../capabilities";
import { routePath } from "../../routes";
import { basedRouteHref } from "../../shell/route-navigation";
import { FrameContext } from "../../shell/frame-context";
import {
  MyAgentsView,
  type MyAgentsViewProps,
} from "../../views/agents/my-agents/my-agents-view";
import type {
  AgentOrder,
  AgentRecord,
} from "../../views/agents/my-agents/model";
import {
  agentFilters,
  agentRow,
  agentsQuery,
  queryFromUiFilters,
  sampleAgentsRow,
  toSearch,
  uiFilters,
  type AgentMemberSpace,
  type AgentPageFacts,
  type AgentsQuery,
} from "./agents-data";
import { useAgentDisconnect } from "./use-agent-disconnect";
import { useAgentRoster } from "./use-agent-roster";
import { usePhone } from "./use-phone";

export type MyAgentsClientProps = {
  namespace: {
    id: string;
    slug: string;
    name: string;
    kind: "personal" | "org";
  };
  viewerId: string;
  username?: string;
  timeZone: string;
  webBase: string;
  source: string;
  initialPage: AgentListPage;
  initialFacts?: AgentPageFacts;
  initialNowMs: number;
  initialQuery: AgentsQuery;
  preservedNamespace?: string;
  memberSpaces: readonly AgentMemberSpace[];
  otherNamespaces: readonly { slug: string; name: string; count: number }[];
  permissions: readonly string[];
  myAgentsBand?: ReactNode;
  myAgentsSetupLine?: ReactNode;
  setupCardLine?: ReactNode;
  agentRefusalEnd?: Readonly<Record<string, ReactNode>>;
};

export function MyAgentsClient({
  namespace,
  viewerId,
  username,
  timeZone,
  webBase,
  source,
  initialPage,
  initialFacts,
  initialNowMs,
  initialQuery,
  preservedNamespace,
  memberSpaces,
  otherNamespaces,
  permissions,
  myAgentsBand,
  myAgentsSetupLine,
  setupCardLine,
  agentRefusalEnd,
}: MyAgentsClientProps) {
  const frameContext = useContext(FrameContext);
  if (!frameContext) {
    throw new Error("MyAgentsClient requires FrameContext from FrameRoute.");
  }
  const phone = usePhone();
  const router = useRouter();

  const [shownQuery, setShownQuery] = useState(initialQuery);
  const [syncedQuery, setSyncedQuery] = useState(initialQuery);
  if (syncedQuery !== initialQuery) {
    setSyncedQuery(initialQuery);
    setShownQuery(initialQuery);
  }
  const [receipt, setReceipt] = useState<string>();
  const pendingQuery = useRef(shownQuery);
  useLayoutEffect(() => {
    pendingQuery.current = shownQuery;
  }, [shownQuery]);
  const searchTimer = useRef<number | undefined>(undefined);
  useEffect(
    () => () => {
      if (searchTimer.current !== undefined) {
        window.clearTimeout(searchTimer.current);
      }
    },
    [],
  );

  const navigateQuery = (next: AgentsQuery, immediate = true) => {
    pendingQuery.current = next;
    setShownQuery(next);
    const apply = () => {
      const search = toSearch(next, preservedNamespace).toString();
      const baseHref =
        basedRouteHref(webBase, "my_agents") ?? routePath("my_agents");
      const url = new URL(baseHref, window.location.origin);
      url.search = search;
      startTransition(() => {
        router.replace(url.href, { scroll: false });
      });
    };
    if (searchTimer.current !== undefined) {
      window.clearTimeout(searchTimer.current);
      searchTimer.current = undefined;
    }
    if (immediate) {
      apply();
    } else {
      searchTimer.current = window.setTimeout(apply, 180);
    }
  };

  const roster = useAgentRoster({
    source,
    initialPage,
    initialFacts,
    initialNowMs,
    namespace: namespace.slug,
    query: initialQuery,
    webBase,
  });

  const reloadAll = async () => {
    try {
      await roster.reloadFirstPage();
      startTransition(() => {
        router.refresh();
      });
    } catch {
      // Keep any offline or failure notice intact if retry fails.
    }
  };

  const disconnect = useAgentDisconnect({
    namespaceId: namespace.id,
    namespaceSlug: namespace.slug,
    namespaceName: namespace.name,
    viewerId,
    readUnfilteredAll: roster.readUnfilteredAll,
    reloadRoster: reloadAll,
    onReceipt: setReceipt,
  });

  const openAgentPage = (name: string) => {
    const href = basedRouteHref(webBase, "agent", { name });
    if (!href) return;
    const url = new URL(href, window.location.origin);
    if (preservedNamespace) {
      url.searchParams.set("namespace", namespace.slug);
    }
    frameContext.frame.onNavigate(url.href);
  };

  const viewerOnly =
    memberSpaces.length > 0 &&
    memberSpaces.every(({ role }) => role === "viewer");
  const agentViewReleased = isReleased(
    "agent_view",
    frameContext.frame.released,
  );
  const canBringBack = !viewerOnly && agentViewReleased;

  const formatOptions = {
    nowMs: roster.nowMs,
    timeZone,
    viewerId,
    namespaceSlug: namespace.slug,
    webBase,
    facts: roster.facts,
  };
  const liveRecords = roster.liveItems.map(
    (item) => agentRow(item, formatOptions).record,
  );
  const historyRecords = roster.historyItems.flatMap((item) => {
    const mapped = agentRow(item, formatOptions);
    if (!mapped.historyLine) return [];
    return [
      {
        ...mapped.record,
        historyLine: mapped.historyLine,
        ...(canBringBack
          ? {
              bringBack: () => {
                openAgentPage(mapped.record.name);
              },
            }
          : {}),
      },
    ];
  });

  const spaces = memberSpaces.map(({ id, slug, name, role }) => ({
    id,
    name,
    href: basedRouteHref(webBase, "space", {
      namespace: namespace.slug,
      space: slug,
    }),
    role:
      role === "viewer"
        ? "Viewer"
        : role === "owner"
          ? "Owner"
          : role === "admin"
            ? "Admin"
            : "Contributor",
  }));

  const canCreateSpace = permissions.includes("write_content");
  const setupSpaceName =
    memberSpaces.find(({ role }) => role !== "viewer")?.name ??
    memberSpaces[0]?.name;

  const personalAgents =
    otherNamespaces.find(({ slug }) => slug === username)?.count ?? 0;

  const viewState: MyAgentsViewProps["state"] = roster.offline
    ? "offline-cached"
    : "ready";

  const onSelection: MyAgentsViewProps["onSelection"] = (selection) => {
    if (selection?.kind !== "agent") return;
    const found =
      liveRecords.find(({ id }) => id === selection.id) ??
      historyRecords.find(({ id }) => id === selection.id);
    if (found) openAgentPage(found.name);
  };

  const onOpenHistory = (record: AgentRecord) => {
    openAgentPage(record.name);
  };

  const liveById = new Set(liveRecords.map(({ id }) => id));

  return (
    <MyAgentsView
      frame={frameContext.frame}
      namespace={namespace.name}
      navigation={{
        namespace: namespace.slug,
        permissions: new Set(permissions),
        spaces: frameContext.frame.spaces,
      }}
      phone={phone}
      records={liveRecords}
      page={{
        total: roster.total,
        continuation: {
          kind: roster.continuationKind,
          onLoadMore: () => {
            void roster.loadMore();
          },
        },
        filters: agentFilters(roster.counts, memberSpaces, shownQuery),
      }}
      sponsoredCount={roster.total}
      personalAgents={personalAgents}
      namespaceKind={namespace.kind}
      username={username}
      otherNamespaces={otherNamespaces}
      spaces={spaces}
      state={viewState}
      selection={null}
      onSelection={onSelection}
      onOpenHistory={onOpenHistory}
      actionsFor={(id) =>
        liveById.has(id)
          ? {
              disconnect: () => {
                const target = liveRecords.find((item) => item.id === id);
                if (target)
                  void disconnect.openOne({ id: target.id, name: target.name });
              },
            }
          : undefined
      }
      empty={{
        createSpaceHref: canCreateSpace
          ? basedRouteHref(webBase, "namespace", { namespace: namespace.slug })
          : undefined,
        sample:
          memberSpaces.length > 0 ? sampleAgentsRow(setupSpaceName) : undefined,
      }}
      history={historyRecords}
      onDisconnectAll={
        roster.total > 0
          ? () => {
              void disconnect.openAll();
            }
          : undefined
      }
      disconnect={disconnect.selection}
      viewerNote={
        viewerOnly && roster.total > 0
          ? `Reads only: you’re a viewer in ${namespace.name}.`
          : undefined
      }
      filters={uiFilters(shownQuery)}
      onFilters={(next) => {
        const latest = pendingQuery.current;
        navigateQuery(
          queryFromUiFilters(next, latest.sort, latest.q, memberSpaces),
        );
      }}
      search={shownQuery.q}
      onSearch={(q) => {
        const latest = pendingQuery.current;
        navigateQuery(agentsQuery({ ...latest, q }, memberSpaces), false);
      }}
      order={shownQuery.sort}
      onOrder={(sort: AgentOrder) => {
        navigateQuery({ ...pendingQuery.current, sort });
      }}
      receipt={receipt}
      onBack={() => {
        const href = basedRouteHref(webBase, "home") ?? routePath("home");
        frameContext.frame.onNavigate(href);
      }}
      onRefresh={() => {
        void reloadAll();
      }}
      myAgentsBand={myAgentsBand}
      myAgentsSetupLine={myAgentsSetupLine}
      setupCardLine={setupCardLine}
      agentRefusalEnd={agentRefusalEnd}
    />
  );
}
