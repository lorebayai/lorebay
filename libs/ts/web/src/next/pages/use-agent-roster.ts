"use client";

import { useCallback, useLayoutEffect, useRef, useState } from "react";
import { z } from "zod";

import {
  listAgents,
  type AgentCounts,
  type AgentListPage,
  type ListedAgent,
} from "../../api/agents";
import {
  agentPageFactsSchema,
  emptyAgentPageFacts,
  mergeAgentPageFacts,
  toRegistrySearch,
  toSearch,
  type AgentPageFacts,
  type AgentsQuery,
  type RegistryQuery,
} from "./agents-data";

const agentsPageResponse = z.object({
  page: listAgents.answer,
  facts: agentPageFactsSchema.optional(),
  disconnectedCount: z.number().int().nonnegative().optional(),
  nowMs: z.number(),
});

export async function readUnfilteredAgents(
  webBase: string,
  namespace: string,
): Promise<ListedAgent[]> {
  const emptyQuery: AgentsQuery = {
    status: [],
    connection: [],
    vendor: [],
    space: [],
    q: "",
    sort: "attention",
  };
  const items: ListedAgent[] = [];
  const seen = new Set<string>();
  let cursor: string | undefined;
  do {
    const response = await fetch(
      webAgentsUrl(webBase, namespace, emptyQuery, false, cursor),
    );
    if (!response.ok) throw new Error("Couldn’t read agents.");
    const payload = agentsPageResponse.parse(await response.json());
    for (const item of payload.page.items) {
      if (!seen.has(item.id)) {
        seen.add(item.id);
        items.push(item);
      }
    }
    cursor = payload.page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return items;
}

type RosterState = {
  generation: object;
  source: string;
  seed: AgentListPage;
  items: readonly ListedAgent[];
  facts: AgentPageFacts;
  counts: AgentCounts | undefined;
  total: number | undefined;
  disconnectedCount: number | undefined;
  resolvedRequests: AgentListPage["resolved_requests"];
  nextCursor: string | null;
  nowMs: number;
  phase: "ready" | "loading" | "failed" | "offline";
  resolvedRequestsPhase: "ready" | "loading" | "failed";
};

function makeState(
  source: string,
  page: AgentListPage,
  nowMs: number,
  facts: AgentPageFacts = emptyAgentPageFacts(),
  disconnectedCount?: number,
): RosterState {
  return {
    generation: {},
    source,
    seed: page,
    items: page.items,
    facts,
    counts: page.counts,
    total: page.total,
    disconnectedCount,
    resolvedRequests: page.resolved_requests,
    nextCursor: page.next_cursor,
    nowMs,
    phase: "ready",
    resolvedRequestsPhase: "ready",
  };
}

function webAgentsUrl(
  webBase: string,
  namespace: string,
  query: AgentsQuery | RegistryQuery,
  all: boolean,
  cursor?: string,
  resolvedRequestsCursor?: string,
): URL {
  const params = all
    ? toRegistrySearch(query as RegistryQuery, namespace)
    : toSearch(query as AgentsQuery, namespace);
  if (all) params.set("all", "true");
  if (cursor) params.set("cursor", cursor);
  if (resolvedRequestsCursor) {
    params.set("resolved_requests_cursor", resolvedRequestsCursor);
  }
  const url = new URL(
    webBase.replace(/\/+$/u, "") + "/web/agents",
    window.location.origin,
  );
  url.search = params.toString();
  return url;
}

export function useAgentRoster({
  source,
  initialPage,
  initialFacts,
  initialDisconnectedCount,
  initialNowMs,
  namespace,
  query,
  webBase,
  all = false,
}: {
  source: string;
  initialPage: AgentListPage;
  initialFacts?: AgentPageFacts;
  initialDisconnectedCount?: number;
  initialNowMs: number;
  namespace: string;
  query: AgentsQuery | RegistryQuery;
  webBase: string;
  all?: boolean;
}) {
  const seedFacts = initialFacts ?? emptyAgentPageFacts();
  const [state, setState] = useState<RosterState>(() =>
    makeState(
      source,
      initialPage,
      initialNowMs,
      seedFacts,
      initialDisconnectedCount,
    ),
  );
  if (state.source !== source || state.seed !== initialPage) {
    setState(
      makeState(
        source,
        initialPage,
        initialNowMs,
        seedFacts,
        initialDisconnectedCount,
      ),
    );
  }

  const activeGeneration = useRef(state.generation);
  useLayoutEffect(() => {
    activeGeneration.current = state.generation;
  }, [state.generation]);
  const inFlight = useRef<{ generation: object; cursor: string } | undefined>(
    undefined,
  );
  const resolvedInFlight = useRef<
    { generation: object; cursor: string } | undefined
  >(undefined);
  const reloadInFlight = useRef<object | undefined>(undefined);

  const loadMore = useCallback(async () => {
    const cursor = state.nextCursor;
    const requestGeneration = state.generation;
    if (
      !cursor ||
      (inFlight.current?.generation === requestGeneration &&
        inFlight.current.cursor === cursor)
    ) {
      return;
    }
    const token = { generation: requestGeneration, cursor };
    inFlight.current = token;
    setState((current) =>
      current.generation === requestGeneration
        ? { ...current, phase: "loading" }
        : current,
    );
    try {
      const response = await fetch(
        webAgentsUrl(webBase, namespace, query, all, cursor),
      );
      if (!response.ok) throw new Error("Couldn’t load more agents.");
      const payload = agentsPageResponse.parse(await response.json());
      if (activeGeneration.current !== requestGeneration) return;
      setState((current) => {
        if (current.generation !== requestGeneration) return current;
        const seen = new Set(current.items.map(({ id }) => id));
        return {
          ...current,
          items: [
            ...current.items,
            ...payload.page.items.filter(({ id }) => !seen.has(id)),
          ],
          facts: mergeAgentPageFacts(
            current.facts,
            payload.facts ?? emptyAgentPageFacts(),
          ),
          nextCursor: payload.page.next_cursor,
          nowMs: payload.nowMs,
          phase: "ready",
        };
      });
    } catch {
      if (activeGeneration.current !== requestGeneration) return;
      const phase = navigator.onLine ? "failed" : "offline";
      setState((current) =>
        current.generation === requestGeneration
          ? { ...current, phase }
          : current,
      );
    } finally {
      if (inFlight.current === token) inFlight.current = undefined;
    }
  }, [all, namespace, query, state.generation, state.nextCursor, webBase]);

  const loadMoreResolvedRequests = useCallback(async () => {
    const cursor = state.resolvedRequests?.next_cursor;
    const requestGeneration = state.generation;
    if (
      !all ||
      !cursor ||
      (resolvedInFlight.current?.generation === requestGeneration &&
        resolvedInFlight.current.cursor === cursor)
    ) {
      return;
    }
    const token = { generation: requestGeneration, cursor };
    resolvedInFlight.current = token;
    setState((current) =>
      current.generation === requestGeneration
        ? { ...current, resolvedRequestsPhase: "loading" }
        : current,
    );
    try {
      const response = await fetch(
        webAgentsUrl(webBase, namespace, query, true, undefined, cursor),
      );
      if (!response.ok) throw new Error("Couldn’t load more requests.");
      const payload = agentsPageResponse.parse(await response.json());
      if (activeGeneration.current !== requestGeneration) return;
      setState((current) => {
        if (current.generation !== requestGeneration) return current;
        const existing = current.resolvedRequests?.items ?? [];
        const seen = new Set(existing.map(({ id }) => id));
        const incoming = payload.page.resolved_requests;
        return {
          ...current,
          resolvedRequests: {
            items: [
              ...existing,
              ...(incoming?.items ?? []).filter(({ id }) => !seen.has(id)),
            ],
            next_cursor: incoming?.next_cursor ?? null,
            private_spaces:
              current.resolvedRequests?.private_spaces ??
              incoming?.private_spaces,
          },
          resolvedRequestsPhase: "ready",
        };
      });
    } catch {
      if (activeGeneration.current !== requestGeneration) return;
      setState((current) =>
        current.generation === requestGeneration
          ? { ...current, resolvedRequestsPhase: "failed" }
          : current,
      );
    } finally {
      if (resolvedInFlight.current === token) {
        resolvedInFlight.current = undefined;
      }
    }
  }, [
    all,
    namespace,
    query,
    state.generation,
    state.resolvedRequests?.next_cursor,
    webBase,
  ]);

  const reloadFirstPage = useCallback(
    async (after?: Promise<void>) => {
      const requestGeneration = activeGeneration.current;
      const request = {};
      reloadInFlight.current = request;
      if (after) await after;
      const stillCurrent = () =>
        activeGeneration.current === requestGeneration &&
        reloadInFlight.current === request;
      if (!stillCurrent()) return;
      const response = await fetch(
        webAgentsUrl(webBase, namespace, query, all),
      );
      if (!response.ok) throw new Error("Couldn’t refresh agents.");
      const payload = agentsPageResponse.parse(await response.json());
      if (!stillCurrent()) return;
      const nextGeneration = {};
      activeGeneration.current = nextGeneration;
      setState((current) =>
        current.generation === requestGeneration
          ? {
              ...current,
              generation: nextGeneration,
              items: payload.page.items,
              facts: payload.facts ?? emptyAgentPageFacts(),
              counts: payload.page.counts,
              total: payload.page.total,
              disconnectedCount:
                payload.disconnectedCount ?? current.disconnectedCount,
              resolvedRequests: payload.page.resolved_requests,
              nextCursor: payload.page.next_cursor,
              nowMs: payload.nowMs,
              phase: "ready",
              resolvedRequestsPhase: "ready",
            }
          : current,
      );
    },
    [all, namespace, query, webBase],
  );

  const readUnfilteredAll = useCallback(async (): Promise<ListedAgent[]> => {
    return readUnfilteredAgents(webBase, namespace);
  }, [namespace, webBase]);

  const liveItems = state.items.filter((item) => item.disconnected === null);
  const historyItems = state.items
    .filter((item) => item.disconnected !== null)
    .sort((a, b) => {
      const aTime = Date.parse(a.disconnected?.at ?? "") || 0;
      const bTime = Date.parse(b.disconnected?.at ?? "") || 0;
      return bTime - aTime;
    });

  return {
    items: state.items,
    liveItems,
    historyItems,
    facts: state.facts,
    counts: state.counts,
    total: state.total ?? liveItems.length,
    disconnectedCount: state.disconnectedCount,
    resolvedRequests: state.resolvedRequests,
    nowMs: state.nowMs,
    continuationKind: state.nextCursor
      ? state.phase === "loading"
        ? ("loading" as const)
        : state.phase === "failed" || state.phase === "offline"
          ? ("failed" as const)
          : ("more" as const)
      : ("end" as const),
    resolvedRequestsContinuationKind: state.resolvedRequests?.next_cursor
      ? state.resolvedRequestsPhase === "loading"
        ? ("loading" as const)
        : state.resolvedRequestsPhase === "failed"
          ? ("failed" as const)
          : ("more" as const)
      : ("end" as const),
    offline: state.phase === "offline",
    loadMore,
    loadMoreResolvedRequests,
    reloadFirstPage,
    readUnfilteredAll,
  };
}
