import { useEffect, useEffectEvent, useRef } from "react";

import type { SeenMark } from "../../api/catch-up";

type Mark = {
  space?: string;
  mark: Extract<SeenMark, { kind: "card" | "all" }>;
};
type Result = { key: string; ok: boolean };
type Delivery = Mark & { finish: (ok: boolean) => Result | undefined };
type Batch = [Delivery, ...Delivery[]];
type BatchAnswer = { results: boolean[]; unattempted: number[] };

function body(namespace: string, marks: Batch) {
  const { mark, space } = marks[0];
  if (marks.length === 1 || mark.kind !== "card")
    return { namespace, space, mark };
  return {
    namespace,
    positions: [
      {
        as_of: mark.as_of,
        cards: marks.map(({ mark, space }) => ({
          space,
          card: mark.kind === "card" ? mark.card : undefined,
        })),
      },
    ],
  };
}

export function useFeedMarks(
  base: string,
  namespace: string,
  settled: (results: Result[]) => void,
) {
  const enqueue = useRef<(key: string, marks: Mark[]) => boolean>(undefined);
  const notify = useEffectEvent(settled);

  useEffect(() => {
    const queue: Delivery[] = [];
    const pending = new Set<string>();
    let timer: ReturnType<typeof setTimeout> | undefined;
    let active = 0;
    let mounted = true;

    async function send(batch: Batch): Promise<BatchAnswer> {
      for (let attempt = 0; attempt < 2; attempt++) {
        try {
          const response = await fetch(`${base}/web/seen-marks`, {
            method: "POST",
            headers: {
              "Content-Type": "application/json",
              "X-Lorebay-Request": "1",
            },
            body: JSON.stringify(body(namespace, batch)),
            keepalive: true,
          });
          if (!response.ok) break;
          if (batch.length === 1) return { results: [true], unattempted: [] };
          const answer = (await response.json()) as boolean[] | BatchAnswer;
          return Array.isArray(answer)
            ? { results: answer, unattempted: [] }
            : answer;
        } catch {
          // A transport failure can happen before the request reaches the server.
        }
      }
      return { results: [], unattempted: [] };
    }

    function drain(leaving = false) {
      clearTimeout(timer);
      timer = undefined;
      while (leaving || !active) {
        const first = queue.shift();
        if (!first) break;
        const batch: Batch = [first];
        if (first.mark.kind === "card") {
          for (let i = 0; i < queue.length && batch.length < 4;) {
            const next = queue.at(i);
            if (!next) break;
            if (
              next.mark.kind === "card" &&
              next.mark.as_of === first.mark.as_of
            ) {
              batch.push(...queue.splice(i, 1));
            } else i++;
          }
        }
        active++;
        void send(batch).then(({ results, unattempted }) => {
          active--;
          const completed = batch.flatMap((entry, index) => {
            if (unattempted.includes(index)) {
              queue.push(entry);
              return [];
            }
            const result = entry.finish(results[index] === true);
            return result ? [result] : [];
          });
          if (mounted && completed.length) notify(completed);
          drain(!mounted || document.hidden);
        });
      }
    }

    function hide() {
      drain(true);
    }
    function visibility() {
      if (document.hidden) hide();
    }

    window.addEventListener("pagehide", hide);
    document.addEventListener("visibilitychange", visibility);
    enqueue.current = (key, marks) => {
      if (pending.has(key)) return false;
      pending.add(key);
      let waiting = marks.length;
      let success = true;
      for (const mark of marks) {
        queue.push({
          ...mark,
          finish(ok) {
            success &&= ok;
            if (--waiting !== 0) return;
            pending.delete(key);
            return { key, ok: success };
          },
        });
      }
      timer ??= setTimeout(drain, 55);
      return true;
    };
    return () => {
      enqueue.current = undefined;
      mounted = false;
      hide();
      window.removeEventListener("pagehide", hide);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [base, namespace]);

  return (key: string, ...marks: Mark[]) => enqueue.current?.(key, marks);
}
