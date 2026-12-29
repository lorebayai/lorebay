import "server-only";

import type {
  AgentOutcomeCounts,
  ReturnedAndFailedAgentRecord,
} from "@lorebay/ui/returned-and-failed";

import { getOwnReturnedFailed } from "../api/figures";
import { call } from "./caller";
import { readConsistentPages } from "./consistent-pages";

function toKinds(point: {
  results_returned: number;
  results_declined: number;
  tasks_failed: number;
  tasks_canceled: number;
}): AgentOutcomeCounts {
  return {
    resultsReturned: point.results_returned,
    resultsDeclined: point.results_declined,
    tasksFailed: point.tasks_failed,
    tasksCanceled: point.tasks_canceled,
  };
}

function sumKinds(counts: AgentOutcomeCounts) {
  return (
    counts.resultsReturned +
    counts.resultsDeclined +
    counts.tasksFailed +
    counts.tasksCanceled
  );
}

export async function readMyAgentsReturned(
  namespace: string,
): Promise<ReturnedAndFailedAgentRecord[]> {
  let namespaceId = namespace;
  const result = await readConsistentPages(
    async (cursor) => {
      const page = await call(getOwnReturnedFailed, {
        namespace: cursor ? namespaceId : namespace,
        cursor,
      });
      if (!cursor) namespaceId = page.subject.id;
      return page;
    },
    (a, b) => a.version === b.version && a.subject.id === b.subject.id,
  );
  if (result === null) {
    throw new Error("Returned and failed changed during both reads");
  }
  return result.items.flatMap<ReturnedAndFailedAgentRecord>(
    ({ refs, points }) => {
      const ref = refs[0];
      const latest = points.at(-1);
      if (!ref || !latest) return [];
      const currentKinds = toKinds(latest);
      const previousPoint = points.length === 2 ? points[0] : undefined;
      const previousKinds = previousPoint ? toKinds(previousPoint) : undefined;
      return [
        {
          id: ref.id,
          agent: ref.name,
          current: sumKinds(currentKinds),
          previous: previousKinds ? sumKinds(previousKinds) : undefined,
          currentKinds,
          previousKinds,
        },
      ];
    },
  );
}
