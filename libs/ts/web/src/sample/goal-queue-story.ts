import { useEffect, useState } from "react";
import { sortWaiting } from "../views/spaces/goals/goal-page/goal-model";
import type {
  Decide,
  Outcome,
  Request,
} from "../views/spaces/requests/request";
import { blocked, question, sampleQueue } from "./goal";

type Held = { outcome: Outcome; until: number };
type Queue = {
  requests: readonly Request[];
  closed: readonly string[];
  selected?: string;
  holds: Readonly<Record<string, Held | undefined>>;
  recorded?: { id: string; outcome: Outcome };
  focus?: "title" | "receipt";
};

const holdMilliseconds = 10_000;

function removeHold(holds: Queue["holds"], id: string): Queue["holds"] {
  return Object.fromEntries(
    Object.entries(holds).filter(([key]) => key !== id),
  );
}

function finish(queue: Queue, id: string, outcome: Outcome): Queue {
  const index = queue.requests.findIndex((request) => request.id === id);
  if (index < 0) return queue;
  const requests = queue.requests.filter((request) => request.id !== id);
  return {
    requests,
    closed: [...queue.closed, id],
    holds: removeHold(queue.holds, id),
    selected:
      id === queue.selected
        ? (requests[index] ?? requests[0])?.id
        : queue.selected,
    recorded: { id, outcome },
    focus: id === queue.selected && requests.length ? "title" : "receipt",
  };
}

function focusWaiting(focus: Queue["focus"]) {
  if (!focus) return;
  const selectors =
    focus === "title"
      ? [
          "[role=dialog] [data-waiting-title]",
          "[data-waiting-card] [data-waiting-title]",
          "[data-decision-dock-button]",
          "[data-decision-receipt]",
        ]
      : ["[data-decision-receipt]", "[data-decision-dock-button]"];
  for (const selector of selectors) {
    const active = Array.from(
      document.querySelectorAll<HTMLElement>(selector),
    ).find((node) => node.getClientRects().length);
    if (active) {
      active.focus({ preventScroll: true });
      break;
    }
  }
}

export function useGoalQueueStory(
  state: string,
  addressed?: readonly Request[],
) {
  const [queue, setQueue] = useState<Queue>(() => {
    const requests = sortWaiting(addressed ?? sampleQueue(state));
    return {
      requests,
      closed: [],
      selected: requests[0]?.id,
      holds:
        state === "answer-receipt"
          ? {
              [question.id]: {
                outcome: { verb: "Answered", answer: "Dec 12" },
                until: Date.now() + holdMilliseconds,
              },
            }
          : {},
    };
  });
  const requests = addressed
    ? sortWaiting(addressed.filter(({ id }) => !queue.closed.includes(id)))
    : queue.requests;
  const index = Math.max(
    0,
    requests.findIndex(({ id }) => id === queue.selected),
  );
  const request = requests[index];
  useEffect(() => {
    const active = Object.entries(queue.holds)
      .flatMap(([id, hold]) => (hold ? [{ id, ...hold }] : []))
      .sort((first, second) => first.until - second.until)[0];
    if (!active) return;
    const timer = window.setTimeout(
      () => {
        setQueue((current) =>
          current.holds[active.id]?.until === active.until
            ? finish(current, active.id, active.outcome)
            : current,
        );
      },
      Math.max(0, active.until - Date.now()),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [queue.holds]);

  useEffect(() => {
    const frame = requestAnimationFrame(() => {
      focusWaiting(queue.focus);
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [queue]);

  const decide: Decide = (verb, answer, _pointer, details) => {
    if (!request) return;
    const outcome = { verb, answer, message: details?.message };
    if (request.options && details?.pickedOptionId) {
      const until = Date.now() + holdMilliseconds;
      setQueue((current) => ({
        ...current,
        requests,
        holds: { ...current.holds, [request.id]: { outcome, until } },
        recorded: undefined,
        focus: "receipt",
      }));
    } else
      setQueue((current) =>
        finish({ ...current, requests }, request.id, outcome),
      );
  };
  return {
    request,
    index,
    length: requests.length,
    held: request ? queue.holds[request.id]?.outcome : undefined,
    recorded: queue.recorded?.outcome,
    resolvedBlocked:
      state === "blocked" && !requests.some(({ id }) => id === blocked.id),
    decide,
    closeRequest: (outcome: Outcome) => {
      if (request)
        setQueue((current) =>
          finish({ ...current, requests }, request.id, outcome),
        );
    },
    clear: () => {
      setQueue((current) => ({
        requests: [],
        closed: [...current.closed, ...requests.map(({ id }) => id)],
        holds: {},
      }));
    },
    move: (direction: -1 | 1) => {
      if (!requests.length) return;
      const next =
        requests[(index + direction + requests.length) % requests.length];
      setQueue((current) => ({
        ...current,
        selected: next?.id,
        focus: "title",
      }));
    },
    undo: () => {
      if (!request) return;
      setQueue((current) => ({
        ...current,
        holds: removeHold(current.holds, request.id),
        focus: "title",
      }));
    },
  };
}
