"use client";

import { useTranslations } from "#translator";
import { LoadMore } from "@lorebay/ui/load-more";
import { useEffect, useRef, useState } from "react";

type AgentRosterContinuation =
  | { kind: "more" | "loading" | "failed"; onLoadMore: () => void }
  | { kind: "end" };

export type AgentRosterPage = {
  /** Total in the caller's authorized roster before search and filters. */
  total: number;
  /** The caller reads and appends the next cursor in the current query's order. */
  continuation: AgentRosterContinuation;
};

export function uniqueAgentRows<Row extends { id: string }>(
  rows: readonly Row[],
  seen = new Set<string>(),
) {
  return rows.filter(({ id }) => {
    if (seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

export function AgentRosterMore({
  continuation,
  narrowed,
  empty,
  onNoMatch,
}: {
  continuation: AgentRosterContinuation;
  /** Whether a search or filter hides agents the total counts. */
  narrowed: boolean;
  /** Whether the list has no rows, so its own words say where it ends. */
  empty: boolean;
  /** Moves focus after the last page a reader loads turns out to hold no match. */
  onNoMatch: () => void;
}) {
  const t = useTranslations();
  const ended = continuation.kind === "end";
  const [grew, setGrew] = useState(!ended);
  if (!ended && !grew) setGrew(true);
  // Some browsers leave focus on the body when a button is clicked.
  const pressed = useRef<{ focused: boolean }>(undefined);
  useEffect(() => {
    if (!ended || !pressed.current) return;
    const { focused } = pressed.current;
    pressed.current = undefined;
    // The focused button left with the footer.
    if (focused && empty && document.activeElement === document.body)
      onNoMatch();
  }, [ended, empty, onNoMatch]);
  // The total already says where a list that came whole ends.
  if (ended && (empty || (!grew && !narrowed))) return null;
  return (
    <LoadMore
      state={continuation.kind}
      onLoad={() => {
        pressed.current = { focused: document.activeElement !== document.body };
        if (!ended) continuation.onLoadMore();
      }}
      label={t("web.agents.registry.loadMoreAgents")}
      loadingLabel={t("web.agents.registry.loadingMoreAgents")}
      failedLabel={t("web.agents.registry.loadMoreAgentsFailed")}
    />
  );
}
