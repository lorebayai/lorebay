"use client";

import { useCallback, useEffect, useRef, useState } from "react";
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
  toSearch,
  type AgentPageFacts,
  type AgentsQuery,
} from "./agents-data";

const agentsPageResponse = z.object({
  page: listAgents.answer,
  facts: agentPageFactsSchema.optional(),
  nowMs: z.number(),
});

type RosterState = {
  source: string;
  seed: AgentListPage;
  items: readonly ListedAgent[];
  facts: AgentPageFacts;
  counts: AgentCounts | undefined;
  total: number | undefined;
  nextCursor: string | null;
  nowMs: number;
  phase: "ready" | "loading" | "failed" | "offline";
};

function makeState(
  source: string,
  page: AgentListPage,
  nowMs: number,
  facts: AgentPageFacts = emptyAgentPageFacts(),
): RosterState {
  return {
    source,
    seed: page,
    items: page.items,
    facts,
    counts: page.counts,
    total: page.total,
    nextCursor: page.next_cursor,
    nowMs,
    phase: "ready",
  };
}

function webAgentsUrl(
  webBase: string,
  namespace: string,
  query: AgentsQuery,
  cursor?: string,
): URL {
  const params = toSearch(query, namespace);
  if (cursor) params.set("cursor", cursor);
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
  initialNowMs,
  namespace,
  query,
  webBase,
}: {
  source: string;
  initialPage: AgentListPage;
  initialFacts?: AgentPageFacts;
  initialNowMs: number;
  namespace: string;
  query: AgentsQuery;
  webBase: string;
}) {
  const seedFacts = initialFacts ?? emptyAgentPageFacts();
  const [state, setState] = useState<RosterState>(() =>
    makeState(source, initialPage, initialNowMs, seedFacts),
  );
  if (state.source !== source || state.seed !== initialPage) {
    setState(makeState(source, initialPage, initialNowMs, seedFacts));
  }

  const activeSource = useRef(source);
  useEffect(() => {
    activeSource.current = source;
  }, [source]);
  const inFlight = useRef<{ source: string; cursor: string } | undefined>(
    undefined,
  );

  const loadMore = useCallback(async () => {
    const cursor = state.nextCursor;
    const requestSource = state.source;
    if (
      !cursor ||
      (inFlight.current?.source === requestSource &&
        inFlight.current.cursor === cursor)
    ) {
      return;
    }
    const token = { source: requestSource, cursor };
    inFlight.current = token;
    setState((current) =>
      current.source === requestSource
        ? { ...current, phase: "loading" }
        : current,
    );
    try {
      const response = await fetch(
        webAgentsUrl(webBase, namespace, query, cursor),
      );
      if (!response.ok) throw new Error("Couldn’t load more agents.");
      const payload = agentsPageResponse.parse(await response.json());
      if (activeSource.current !== requestSource) return;
      setState((current) => {
        if (current.source !== requestSource) return current;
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
      if (activeSource.current !== requestSource) return;
      const phase = navigator.onLine ? "failed" : "offline";
      setState((current) =>
        current.source === requestSource ? { ...current, phase } : current,
      );
    } finally {
      if (inFlight.current === token) inFlight.current = undefined;
    }
  }, [namespace, query, state.nextCursor, state.source, webBase]);

  const reloadFirstPage = useCallback(async () => {
    const requestSource = activeSource.current;
    const response = await fetch(webAgentsUrl(webBase, namespace, query));
    if (!response.ok) throw new Error("Couldn’t refresh agents.");
    const payload = agentsPageResponse.parse(await response.json());
    if (activeSource.current !== requestSource) return;
    setState(
      makeState(
        requestSource,
        payload.page,
        payload.nowMs,
        payload.facts ?? emptyAgentPageFacts(),
      ),
    );
  }, [namespace, query, webBase]);

  const readUnfilteredAll = useCallback(async (): Promise<ListedAgent[]> => {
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
        webAgentsUrl(webBase, namespace, emptyQuery, cursor),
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
  }, [namespace, webBase]);

  const liveItems = state.items.filter((item) => item.disconnected === null);
  const historyItems = state.items.filter((item) => item.disconnected !== null);

  return {
    liveItems,
    historyItems,
    facts: state.facts,
    counts: state.counts,
    total: state.total ?? liveItems.length,
    nowMs: state.nowMs,
    continuationKind: state.nextCursor
      ? state.phase === "loading"
        ? ("loading" as const)
        : state.phase === "failed" || state.phase === "offline"
          ? ("failed" as const)
          : ("more" as const)
      : ("end" as const),
    offline: state.phase === "offline",
    loadMore,
    reloadFirstPage,
    readUnfilteredAll,
  };
}
