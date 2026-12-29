"use client";

import { useState } from "react";
import type { Request } from "./request";

/** Once `changed`, keeps returning what was drawn until `show` is called. */
export function useHeld<T>(latest: T, changed: (drawn: T) => boolean) {
  const [drawn, setDrawn] = useState(latest);
  const held = changed(drawn);
  if (!held && drawn !== latest) setDrawn(latest);
  return {
    shown: held ? drawn : latest,
    held,
    show: () => {
      setDrawn(() => latest);
    },
  };
}

const proposalsOf = ({ review, reviewError }: Request) =>
  review?.kind === "knowledge" && !reviewError ? review.proposals : [];

type Held = { id: string; revised_at?: string; change: { hash: string } };

// A held copy still shows what was decided since it was read.
function withDecided(drawn: Request, latest: Request): Request {
  const review = drawn.review;
  if (review?.kind !== "knowledge") return drawn;
  const proposals = review.proposals.map(
    (read) =>
      proposalsOf(latest).find(
        (next) =>
          next.id === read.id &&
          next.state !== "open" &&
          next.change.hash === read.change.hash,
      ) ?? read,
  );
  return { ...drawn, review: { ...review, proposals } };
}

/** Keeps a revised Knowledge change as it was read until its reader asks for the new one. */
export function useHeldRequest(latest: Request) {
  const newer = ({ id, change }: Held) =>
    proposalsOf(latest).find(
      (next) =>
        next.id === id &&
        next.state === "open" &&
        next.change.hash !== change.hash,
    );
  const { shown, held, show } = useHeld(
    latest,
    (drawn) =>
      (drawn.recordId ?? drawn.id) === (latest.recordId ?? latest.id) &&
      proposalsOf(drawn).some(newer),
  );
  return {
    request: held ? withDecided(shown, latest) : shown,
    revised: (proposal: Held) => {
      const next = newer(proposal);
      // Core rewrites a pending change when its entry changes, and leaves `revised_at`.
      const rewritten = next?.revised_at === proposal.revised_at;
      return next && { at: rewritten ? undefined : next.revised_at, show };
    },
  };
}
