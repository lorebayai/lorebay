import { useEffect, useEffectEvent, useRef } from "react";
import { z } from "zod";

import type { SeenMark } from "../../api/catch-up";
import { useWebSettings } from "../../shell/web-settings";
import type { RetainedRead } from "./feed-data";

const uuidValue = z.uuid();

function hasIdScope(followup: Followup | undefined): boolean {
  if (!followup) return true;
  return followup.queries.every((raw) => {
    const params = new URLSearchParams(raw);
    const namespace = params.get("namespace");
    const space = params.get("space");
    return (
      namespace !== null &&
      uuidValue.safeParse(namespace).success &&
      (space === null || uuidValue.safeParse(space).success)
    );
  });
}

type Mark = {
  space?: string;
  mark: Extract<SeenMark, { kind: "card" | "all" }>;
};
type MarkResult = boolean | "stale_position";
type Followup = {
  queries: string[];
  candidates: { key: string; input: Mark; ids: string[] }[];
  applied?: boolean;
};
type Delivery = {
  key: string;
  input: Mark;
  followup?: Followup;
  resolve: (result: MarkResult) => void;
  result: Promise<MarkResult>;
};
type BatchAnswer = { results: MarkResult[]; unattempted: number[] };

const outboxes = new Map<string, ReturnType<typeof outbox>>();
// Leave room for other keepalive writes from the same document.
const keepaliveLimit = 60 * 1024;
let keepaliveBytes = 0;

export function readCardStates(
  base: string,
  queries: string[],
  signal?: AbortSignal,
) {
  return Promise.all(
    queries.map(async (query) => {
      for (let attempt = 0; attempt < 2 && !signal?.aborted; attempt++) {
        try {
          const response = await fetch(`${base}/web/feed?${query}`, { signal });
          if (response.ok) return (await response.json()) as RetainedRead;
        } catch {
          // A refresh can supersede this read while its response is in flight.
        }
      }
      return undefined;
    }),
  );
}

function body(namespace: string, first: Delivery, batch: Delivery[]) {
  const { mark, space } = first.input;
  if (batch.length === 1 || mark.kind !== "card")
    return { namespace, space, mark };
  return {
    namespace,
    positions: [
      {
        as_of: mark.as_of,
        cards: batch.map(({ input: { mark, space } }) => ({
          space,
          card: mark.kind === "card" ? mark.card : undefined,
        })),
      },
    ],
  };
}

function positionKey({ mark }: Mark) {
  // A read position carries separate stored coverage for Mark all and each card.
  return JSON.stringify([mark.as_of, mark.kind === "card" ? mark.card : null]);
}

function outbox(
  base: string,
  namespace: string,
  storageKey: string,
  getSeenDelayMs: () => number,
) {
  const pending = new Map<string, Delivery>();
  const active = new Set<Delivery>();
  const sentOnExit = new Set<string>();
  const rejectedPositions = new Set<string>();
  let timer: ReturnType<typeof setTimeout> | undefined;
  let leaving = true;

  function add(key: string, input: Mark, followup?: Followup) {
    if (rejectedPositions.has(positionKey(input)))
      return Promise.resolve<MarkResult>("stale_position");
    const existing = pending.get(key);
    if (existing) return existing.result;
    const { promise: result, resolve } = Promise.withResolvers<MarkResult>();
    pending.set(key, { key, input, followup, resolve, result });
    return result;
  }

  try {
    const saved = sessionStorage.getItem(storageKey);
    for (const [key, input, followup] of (saved ? JSON.parse(saved) : []) as [
      string,
      Mark,
      Followup?,
    ][]) {
      const safeFollowup = hasIdScope(followup) ? followup : undefined;
      void add(key, input, safeFollowup);
    }
  } catch {
    // The in-memory queue is still available when browser storage is blocked.
  }

  function save() {
    try {
      if (pending.size) {
        sessionStorage.setItem(
          storageKey,
          JSON.stringify(
            [...pending.values()].map(({ key, input, followup }) => [
              key,
              input,
              followup,
            ]),
          ),
        );
      } else {
        sessionStorage.removeItem(storageKey);
      }
    } catch {
      // The in-memory queue still retains outstanding writes.
    }
  }

  async function send(
    payload: string,
    size: number,
    single: boolean,
  ): Promise<BatchAnswer | undefined> {
    for (let attempt = 0; attempt < 2; attempt++) {
      if (attempt && leaving) break;
      const keepalive = keepaliveBytes + size <= keepaliveLimit;
      if (leaving && !keepalive) break;
      if (keepalive) keepaliveBytes += size;
      try {
        const response = await fetch(`${base}/web/seen-marks`, {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "X-Lorebay-Request": "1",
          },
          body: payload,
          keepalive,
        });
        if (response.status === 503 && leaving) return;
        if (response.status === 422)
          return { results: ["stale_position"], unattempted: [] };
        if (!response.ok) return { results: [], unattempted: [] };
        if (single) return { results: [true], unattempted: [] };
        const answer = (await response.json()) as MarkResult[] | BatchAnswer;
        return Array.isArray(answer)
          ? { results: answer, unattempted: [] }
          : answer;
      } catch {
        // A transport failure can happen before the request reaches the server.
      } finally {
        if (keepalive) keepaliveBytes -= size;
      }
    }
  }

  async function reconcile(entry: Delivery, followup: Followup) {
    active.add(entry);
    const states = await readCardStates(base, followup.queries);
    active.delete(entry);
    if (leaving && states.some((batch) => !batch)) return;
    const unseen = new Set(
      states.flatMap(
        (batch) => batch?.items.flatMap(({ unseen }) => unseen) ?? [],
      ),
    );
    pending.delete(entry.key);
    const later = [...pending.values()];
    pending.clear();
    const writes = followup.candidates.flatMap(({ ids, key, input }) =>
      ids.some((id) => unseen.has(id)) ? [add(key, input)] : [],
    );
    for (const queued of later) {
      const duplicate = pending.get(queued.key);
      if (duplicate) void duplicate.result.then(queued.resolve);
      else pending.set(queued.key, queued);
    }
    save();
    drain();
    const written = await Promise.all(writes);
    entry.resolve(
      written.includes("stale_position")
        ? "stale_position"
        : states.every(Boolean) && written.every((result) => result === true),
    );
  }

  function drain() {
    clearTimeout(timer);
    timer = undefined;
    if (!leaving && active.size) return;
    const groups = new Map<string, Delivery[]>();
    for (const entry of pending.values()) {
      if (
        !active.has(entry) &&
        rejectedPositions.has(positionKey(entry.input))
      ) {
        pending.delete(entry.key);
        entry.resolve("stale_position");
        save();
        continue;
      }
      const { as_of, kind } = entry.input.mark;
      if (kind === "all") {
        if (active.size || entry !== pending.values().next().value) break;
        if (entry.followup?.applied) {
          if (!leaving) void reconcile(entry, entry.followup);
          return;
        }
        if (!leaving || !sentOnExit.has(as_of)) groups.set(entry.key, [entry]);
        break;
      }
      if (active.has(entry) || (leaving && sentOnExit.has(as_of))) continue;
      const group = groups.get(as_of);
      if (!group) groups.set(as_of, [entry]);
      else if (group.length < 100) group.push(entry);
    }
    for (const batch of groups.values()) {
      const first = batch[0];
      if (!first) continue;
      const position = first.input.mark.as_of;
      if (leaving && sentOnExit.has(position)) continue;
      const payload = JSON.stringify(body(namespace, first, batch));
      const size = new TextEncoder().encode(payload).length;
      if (leaving && keepaliveBytes + size > keepaliveLimit) continue;
      if (leaving) sentOnExit.add(position);
      for (const entry of batch) active.add(entry);
      void send(payload, size, batch.length === 1).then((answer) => {
        for (const [index, entry] of batch.entries()) {
          active.delete(entry);
          if ((!answer && leaving) || answer?.unattempted.includes(index))
            continue;
          const result = answer?.results[index] ?? false;
          if (result === "stale_position")
            rejectedPositions.add(positionKey(entry.input));
          if (result === true && entry.followup) {
            entry.followup.applied = true;
            continue;
          }
          pending.delete(entry.key);
          entry.resolve(result);
        }
        save();
        drain();
      });
      if (!leaving) break;
    }
  }

  return {
    canMark(input: Mark) {
      return !rejectedPositions.has(positionKey(input));
    },
    outstanding() {
      return [...pending.values()].map(({ result }) => result);
    },
    enqueue(key: string, input: Mark, followup?: Followup) {
      const identity =
        input.mark.kind === "all" ? `all:${input.mark.as_of}` : key;
      const result = add(identity, input, followup);
      save();
      if (leaving) drain();
      else timer ??= setTimeout(drain, getSeenDelayMs());
      return result;
    },
    hide: () => {
      if (!leaving) {
        leaving = true;
        for (const { input } of active) sentOnExit.add(input.mark.as_of);
      }
      drain();
    },
    resume() {
      leaving = false;
      sentOnExit.clear();
      drain();
    },
  };
}

export function useFeedMarks(
  base: string,
  namespace: string,
  viewerId: string,
  enabled: boolean,
  refreshed: () => void,
) {
  const seenDelayMs = useWebSettings().forms.seenDelayMs;
  const delayRef = useRef(seenDelayMs);
  useEffect(() => {
    delayRef.current = seenDelayMs;
  }, [seenDelayMs]);
  const sender = useRef<ReturnType<typeof outbox>>(undefined);
  const refresh = useEffectEvent(refreshed);
  useEffect(() => {
    if (!enabled) return;
    const key = JSON.stringify(["feed-marks", base, viewerId, namespace]);
    const queue =
      outboxes.get(key) ?? outbox(base, namespace, key, () => delayRef.current);
    outboxes.set(key, queue);
    sender.current = queue;
    const outstanding = queue.outstanding();
    let connected = true;
    if (outstanding.length)
      void Promise.all(outstanding).then(() => {
        if (connected) refresh();
      });
    function visibility() {
      if (document.hidden) queue.hide();
      else queue.resume();
    }
    window.addEventListener("pagehide", queue.hide);
    window.addEventListener("pageshow", visibility);
    document.addEventListener("visibilitychange", visibility);
    if (!document.hidden) queue.resume();
    return () => {
      connected = false;
      sender.current = undefined;
      queue.hide();
      window.removeEventListener("pagehide", queue.hide);
      window.removeEventListener("pageshow", visibility);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [base, enabled, namespace, viewerId]);
  return sender;
}
