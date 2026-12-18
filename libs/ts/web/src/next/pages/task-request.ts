import type { TaskDetail, TaskRequestDetail } from "../../api/tasks";
import { oldestWaitingRequest } from "./task-projection";

type WaitingRequest = TaskDetail["waiting_requests"][number];

/** Orders waiting requests from oldest asked to newest, preserving tie order. */
export function chronologicalWaitingRequests(
  requests: readonly WaitingRequest[],
): WaitingRequest[] {
  return [...requests].sort((left, right) => {
    const leftAt = Date.parse(left.asked_at);
    const rightAt = Date.parse(right.asked_at);
    if (!Number.isFinite(leftAt) || !Number.isFinite(rightAt)) return 0;
    return leftAt - rightAt;
  });
}

/** Open waiting requests held by `reader`, oldest first. */
export function waitingRequestsForReader(
  requests: readonly WaitingRequest[],
  reader: string | undefined,
): WaitingRequest[] {
  if (!reader) return [];
  return chronologicalWaitingRequests(requests).filter(
    (request) => request.waits_on?.id === reader,
  );
}

/**
 * Picks which open hold a waiting task centers on: an explicit key/id focus
 * when present, otherwise the reader's oldest actionable hold, otherwise the
 * overall oldest hold read-only.
 */
export function pickWaitingRequest(
  requests: readonly WaitingRequest[],
  reader: string | undefined,
  focused?: string,
): WaitingRequest | undefined {
  if (requests.length === 0) return undefined;
  const ordered = chronologicalWaitingRequests(requests);
  if (focused) {
    const matched = ordered.find(
      ({ id, key }) => id === focused || key === focused,
    );
    if (matched) return matched;
  }
  const readable = waitingRequestsForReader(ordered, reader)[0];
  if (readable) return readable;
  return oldestWaitingRequest(ordered);
}

export async function readTaskWaitingRequests(
  {
    namespace,
    space,
    task,
    reader,
    focused,
  }: {
    namespace: string;
    space: string;
    task: TaskDetail;
    reader: string | undefined;
    focused?: string;
  },
  fetchRequest: (input: {
    namespace: string;
    space: string;
    request: string;
  }) => Promise<TaskRequestDetail | undefined>,
): Promise<{
  waitingRequest: TaskRequestDetail | undefined;
  waitingRequests: Readonly<Record<string, TaskRequestDetail>>;
}> {
  if (task.state !== "waiting" || task.waiting_requests.length === 0) {
    return { waitingRequest: undefined, waitingRequests: {} };
  }
  const selected = pickWaitingRequest(task.waiting_requests, reader, focused);
  const readable = waitingRequestsForReader(task.waiting_requests, reader);
  const idsToLoad = new Set<string>();
  for (const request of readable) idsToLoad.add(request.id);
  if (selected) idsToLoad.add(selected.id);
  if (idsToLoad.size === 0) {
    return { waitingRequest: undefined, waitingRequests: {} };
  }
  const entries = await Promise.all(
    [...idsToLoad].map(async (id) => {
      const detail = await fetchRequest({ namespace, space, request: id });
      return detail ? ([detail.id, detail] as const) : undefined;
    }),
  );
  const waitingRequests: Record<string, TaskRequestDetail> = {};
  for (const entry of entries) {
    if (entry) waitingRequests[entry[0]] = entry[1];
  }
  const waitingRequest =
    (selected ? waitingRequests[selected.id] : undefined) ??
    readable.map(({ id }) => waitingRequests[id]).find(Boolean);
  return { waitingRequest, waitingRequests };
}
