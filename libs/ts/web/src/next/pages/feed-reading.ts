import { useEffect, useEffectEvent, useRef } from "react";

import type { SeenMark } from "../../api/catch-up";

type Mark = {
  space?: string;
  mark: Extract<SeenMark, { kind: "card" | "all" }>;
};
type Queued = Mark & { key: string };

function body(namespace: string, marks: Queued[]) {
  const [first, second] = marks;
  if (first && !second) {
    const { mark, space } = first;
    return { namespace, space, mark };
  }
  const positions = new Map<
    string,
    { as_of: string; cards: { space: string; card: string }[] }
  >();
  for (const { mark, space } of marks) {
    if (mark.kind !== "card" || !space) continue;
    const position = positions.get(mark.as_of) ?? {
      as_of: mark.as_of,
      cards: [],
    };
    position.cards.push({ card: mark.card, space });
    positions.set(mark.as_of, position);
  }
  return { namespace, positions: [...positions.values()] };
}

export function useFeedMarks(
  base: string,
  namespace: string,
  settled: (results: { key: string; ok: boolean }[]) => void,
) {
  const queue = useRef(new Map<string, Queued>());
  const inFlight = useRef<Queued[]>([]);
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  const notify = useEffectEvent(settled);

  useEffect(() => {
    let mounted = true;
    const send = (marks: Queued[], keepalive = false) =>
      fetch(`${base}/web/seen-marks`, {
        method: "POST",
        headers: {
          "Content-Type": "application/json",
          "X-Lorebay-Request": "1",
        },
        body: JSON.stringify(body(namespace, marks)),
        keepalive,
      });

    async function flush() {
      timer.current = undefined;
      if (inFlight.current.length || !queue.current.size) return;
      const results: { key: string; ok: boolean }[] = [];
      while (mounted && queue.current.size) {
        const first = queue.current.values().next().value;
        if (!first) break;
        const position =
          first.mark.kind === "card" ? first.mark.as_of : undefined;
        const batch = position
          ? [...queue.current.values()]
              .filter(
                ({ mark }) => mark.kind === "card" && mark.as_of === position,
              )
              .slice(0, 50)
          : [first];
        inFlight.current = batch;
        for (const { key } of batch) queue.current.delete(key);
        let accepted: boolean[] = [];
        for (let attempt = 0; attempt < 2; attempt++) {
          try {
            const response = await send(batch);
            if (response.ok)
              accepted =
                batch.length === 1
                  ? [true]
                  : ((await response.json()) as boolean[]);
            break;
          } catch {
            // A transport failure can happen before the request reaches the server.
          }
        }
        results.push(
          ...batch.map(({ key }, index) => ({
            key,
            ok: accepted[index] === true,
          })),
        );
      }
      inFlight.current = [];
      if (mounted) notify(results);
    }

    let sendingOnHide = false;
    function hide() {
      if (sendingOnHide) return;
      sendingOnHide = true;
      // Send each seal once, including the current batch in case navigation cancels it.
      const marks = [...inFlight.current, ...queue.current.values()];
      const cards = marks.filter(({ mark }) => mark.kind === "card");
      const writes: Promise<Response>[] = [];
      for (let start = 0; start < cards.length; start += 100)
        writes.push(send(cards.slice(start, start + 100), true));
      for (const mark of marks)
        if (mark.mark.kind !== "card") writes.push(send([mark], true));
      void Promise.allSettled(writes).then(() => {
        sendingOnHide = false;
      });
    }

    function visibility() {
      if (document.hidden) {
        hide();
        void flush();
      }
    }

    window.addEventListener("pagehide", hide);
    document.addEventListener("visibilitychange", visibility);
    schedule.current = () => {
      timer.current ??= setTimeout(() => {
        void flush();
      }, 55);
    };
    return () => {
      mounted = false;
      clearTimeout(timer.current);
      timer.current = undefined;
      hide();
      window.removeEventListener("pagehide", hide);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [base, namespace]);

  const schedule = useRef<() => void>(undefined);
  return (key: string, mark: Mark) => {
    if (
      queue.current.has(key) ||
      inFlight.current.some((entry) => entry.key === key)
    )
      return false;
    queue.current.set(key, { key, ...mark });
    schedule.current?.();
    return true;
  };
}
