"use client";

import { Button } from "@lorebay/ui/button";
import styles from "./roster-page.module.css";

type AgentRosterContinuation =
  | { kind: "more" | "loading" | "failed"; onLoadMore: () => void }
  | { kind: "end" };

export type AgentRosterPage = {
  /** Total in the caller's authorized roster before search and filters. */
  total: number;
  /** Matching total, when the caller can determine it independently of the cursor. */
  matchingTotal?: number;
  /** The caller reads and appends the next cursor in the current query's order. */
  continuation: AgentRosterContinuation;
};

export function uniqueAgentRows<Row extends { id: string }>(
  rows: readonly Row[],
) {
  const seen = new Set<string>();
  return rows.filter(({ id }) => {
    if (seen.has(id)) return false;
    seen.add(id);
    return true;
  });
}

export function AgentRosterMore({
  page: { continuation, matchingTotal },
  shown,
  offline,
  phone,
}: {
  page: AgentRosterPage;
  shown: number;
  offline?: boolean;
  phone?: boolean;
}) {
  const { kind } = continuation;
  const disabled = offline || kind === "loading";
  return (
    <div className={styles.more} role="status">
      {matchingTotal !== undefined && (
        <span>
          {shown} of {matchingTotal} agents shown
        </span>
      )}
      {kind === "end" ? (
        <span>End of list.</span>
      ) : (
        <Button
          variant="ghost"
          size={phone ? "touch" : "md"}
          aria-disabled={disabled}
          onClick={() => {
            if (!disabled) continuation.onLoadMore();
          }}
        >
          {kind === "loading"
            ? "Loading more agents…"
            : kind === "failed"
              ? "Retry loading agents"
              : "Load more agents"}
        </Button>
      )}
    </div>
  );
}
