import { host } from "@host";

import { listSpaceFiles, type FileGroup } from "../../api/files";
import {
  listTasks,
  readTask,
  type TaskDetail,
  type TaskSummary,
} from "../../api/tasks";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import {
  viewStateKey,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { FilesClient } from "./files-client";
import {
  deliveryTimeMs,
  latestResultsMaxSlots,
  parseFilesQuery,
  selectLatestFileTarget,
  spaceFileHref,
  taskDeliveryFromRecord,
  type FilesAnswer,
  type FilesSearch,
  type TaskDelivery,
} from "./files-data";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";

type Params = { namespace: string; space: string };
type TaskRecord = TaskSummary | TaskDetail;
type FilesScene = Pick<
  SceneNavigation,
  "namespace" | "spaceId" | "spaceSlug" | "navigation"
>;

const DONE_WINDOW_MS = 7 * 24 * 60 * 60 * 1000;
const DONE_WINDOW_BUFFER_MS = 5 * 60 * 1000;
const MAX_TASK_GROUP_PAGES = 25;
const MAX_FALLBACK_FILE_PAGES = 10;
const READ_CONCURRENCY = 8;

function isMissingError(error: unknown): boolean {
  return (
    error instanceof WebApiError &&
    error.kind === "problem" &&
    error.status === 404
  );
}

async function mapConcurrent<T, R>(
  items: readonly T[],
  limit: number,
  run: (item: T) => Promise<R>,
): Promise<R[]> {
  if (items.length === 0) return [];
  const results = new Array<R>(items.length);
  let cursor = 0;
  const workerCount = Math.min(limit, items.length);
  await Promise.all(
    Array.from({ length: workerCount }, async () => {
      while (cursor < items.length) {
        const index = cursor;
        cursor += 1;
        const item = items[index];
        if (item !== undefined) results[index] = await run(item);
      }
    }),
  );
  return results;
}

async function readOptionalTask(
  scope: Params,
  task: string,
): Promise<TaskDetail | undefined> {
  return call(readTask, { ...scope, task }).catch((error: unknown) => {
    if (isMissingError(error)) return undefined;
    throw error;
  });
}

async function readOptionalTaskFiles(
  scope: Params,
  task: string,
): Promise<FileGroup | undefined> {
  const answer = await call(listSpaceFiles, { ...scope, task, limit: 1 }).catch(
    (error: unknown) => {
      if (isMissingError(error)) return undefined;
      throw error;
    },
  );
  return answer?.items[0];
}

function minStateChangeMs(
  items: readonly { readonly state_changed_at: string }[],
): number {
  let min = Infinity;
  for (const item of items) {
    const ms = Date.parse(item.state_changed_at);
    if (Number.isFinite(ms) && ms < min) min = ms;
  }
  return Number.isFinite(min) ? min : -Infinity;
}

async function loadOldestFirstGroup(
  scope: Params,
  taskById: Map<string, TaskRecord>,
  group: "to_review" | "returned",
  initialCursor: string | null | undefined,
): Promise<void> {
  let cursor = initialCursor ?? null;
  let pages = 0;
  while (cursor && pages < MAX_TASK_GROUP_PAGES) {
    pages += 1;
    const page = await call(listTasks, { ...scope, group, limit: 20, cursor });
    for (const item of page.items) taskById.set(item.task_id, item);
    cursor = page.items.length > 0 ? page.next_cursor : null;
  }
}

async function resolveLatestDeliveries({
  scope,
  scene,
  answer,
  tasks,
  nowMs,
}: {
  scope: Params;
  scene: FilesScene;
  answer: FilesAnswer;
  tasks: Awaited<
    ReturnType<typeof call<typeof listTasks.input, typeof listTasks.answer>>
  >;
  nowMs: number;
}): Promise<{
  deliveries: Record<string, TaskDelivery>;
  extraGroups: FileGroup[];
}> {
  if (
    answer.items.length === 0 ||
    spaceFileHref(host.bases.web, scene, "F-1") === undefined
  ) {
    return { deliveries: {}, extraGroups: [] };
  }

  const taskById = new Map<string, TaskRecord>(
    tasks.items.map((item) => [item.task_id, item]),
  );

  // Server orders `to_review` and `returned` oldest-first, so newer tasks can sit past page 1.
  await Promise.all(
    (["to_review", "returned"] as const).map((group) =>
      loadOldestFirstGroup(
        scope,
        taskById,
        group,
        tasks.groups?.find((entry) => entry.group === group)?.next_cursor,
      ),
    ),
  );

  const groupsById = new Map<string, FileGroup>(
    answer.items.map((group) => [group.task.task_id, group]),
  );
  const seenGroupIds = new Set(groupsById.keys());
  const extraGroups: FileGroup[] = [];
  const deliveries: Record<string, TaskDelivery> = {};
  const evaluated = new Set<string>();
  const filled: { taskId: string; deliveredMs: number }[] = [];

  let doneCursor =
    tasks.groups?.find((entry) => entry.group === "done")?.next_cursor ?? null;
  let donePages = 0;
  let lastDoneMs = minStateChangeMs(
    tasks.items.filter((item) => item.group === "done"),
  );

  let resolving = true;
  while (resolving) {
    const candidates: {
      task: TaskRecord;
      delivery: TaskDelivery;
      deliveredMs: number;
    }[] = [];
    for (const task of taskById.values()) {
      if (evaluated.has(task.task_id)) continue;
      const delivery = taskDeliveryFromRecord(task);
      if (!delivery) continue;
      candidates.push({
        task,
        delivery,
        deliveredMs: deliveryTimeMs(delivery),
      });
    }
    candidates.sort(
      (a, b) =>
        b.deliveredMs - a.deliveredMs ||
        a.task.task_id.localeCompare(b.task.task_id),
    );
    filled.sort((a, b) => b.deliveredMs - a.deliveredMs);

    const fifthFilled = filled[latestResultsMaxSlots - 1];
    const top = candidates[0];
    const canMoreDoneBeatCutoff =
      doneCursor !== null &&
      donePages < MAX_TASK_GROUP_PAGES &&
      (!fifthFilled || lastDoneMs > fifthFilled.deliveredMs);
    const canCandidateBeatCutoff =
      top !== undefined &&
      (!fifthFilled || top.deliveredMs > fifthFilled.deliveredMs);
    if (!canMoreDoneBeatCutoff && !canCandidateBeatCutoff) {
      resolving = false;
      continue;
    }

    if (
      doneCursor !== null &&
      donePages < MAX_TASK_GROUP_PAGES &&
      (!top || top.deliveredMs < lastDoneMs)
    ) {
      const nextDone = await call(listTasks, {
        ...scope,
        group: "done",
        limit: 20,
        cursor: doneCursor,
      });
      donePages += 1;
      for (const item of nextDone.items) taskById.set(item.task_id, item);
      const pageMin = minStateChangeMs(nextDone.items);
      if (Number.isFinite(pageMin)) {
        lastDoneMs = Number.isFinite(lastDoneMs)
          ? Math.min(lastDoneMs, pageMin)
          : pageMin;
      }
      doneCursor = nextDone.items.length > 0 ? nextDone.next_cursor : null;
      continue;
    }

    if (!top) {
      resolving = false;
      continue;
    }

    const eligible =
      doneCursor !== null && donePages < MAX_TASK_GROUP_PAGES
        ? candidates.filter((entry) => entry.deliveredMs >= lastDoneMs)
        : candidates;
    const batch = eligible.slice(
      0,
      Math.max(1, latestResultsMaxSlots - filled.length),
    );
    for (const entry of batch) evaluated.add(entry.task.task_id);

    if (answer.next_cursor !== null) {
      const toFetch = batch.filter(
        (entry) => !groupsById.has(entry.task.task_id),
      );
      const fetched = await mapConcurrent(toFetch, READ_CONCURRENCY, (entry) =>
        readOptionalTaskFiles(scope, entry.task.key),
      );
      for (const group of fetched) {
        if (!group) continue;
        groupsById.set(group.task.task_id, group);
        if (!seenGroupIds.has(group.task.task_id)) {
          seenGroupIds.add(group.task.task_id);
          extraGroups.push(group);
        }
      }
    }

    for (const entry of batch) {
      const group = groupsById.get(entry.task.task_id);
      if (group && selectLatestFileTarget(host.bases.web, scene, group)) {
        deliveries[entry.task.task_id] = entry.delivery;
        filled.push({
          taskId: entry.task.task_id,
          deliveredMs: entry.deliveredMs,
        });
      }
    }
  }

  for (const group of answer.items) {
    if (deliveries[group.task.task_id]) continue;
    const record = taskById.get(group.task.task_id);
    if (!record) continue;
    const delivery = taskDeliveryFromRecord(record);
    if (delivery && selectLatestFileTarget(host.bases.web, scene, group)) {
      deliveries[group.task.task_id] = delivery;
    }
  }

  filled.sort((a, b) => b.deliveredMs - a.deliveredMs);
  const fifthFilled = filled[latestResultsMaxSlots - 1];
  const sevenDayCutoffMs = nowMs - DONE_WINDOW_MS + DONE_WINDOW_BUFFER_MS;
  // `listTasks` drops `done` tasks older than 7 days; inspect file pages when slots remain open.
  if (
    filled.length < latestResultsMaxSlots ||
    (fifthFilled !== undefined && fifthFilled.deliveredMs < sevenDayCutoffMs)
  ) {
    let pageItems: readonly FileGroup[] | undefined = answer.items;
    let fileCursor: string | null = answer.next_cursor;
    let fallbackPages = 0;

    while (pageItems !== undefined) {
      const candidates = pageItems.filter(
        (group) =>
          selectLatestFileTarget(host.bases.web, scene, group) !== undefined,
      );
      for (const group of candidates) {
        if (!seenGroupIds.has(group.task.task_id)) {
          seenGroupIds.add(group.task.task_id);
          groupsById.set(group.task.task_id, group);
          extraGroups.push(group);
        }
      }

      const missing = candidates.filter(
        ({ task }) => !taskById.has(task.task_id),
      );
      const extras = await mapConcurrent(
        missing,
        READ_CONCURRENCY,
        ({ task }) => readOptionalTask(scope, task.key),
      );
      for (const item of extras) {
        if (item) taskById.set(item.task_id, item);
      }

      for (const group of candidates) {
        if (deliveries[group.task.task_id]) continue;
        const record = taskById.get(group.task.task_id);
        if (!record) continue;
        const delivery = taskDeliveryFromRecord(record);
        if (!delivery) continue;
        deliveries[group.task.task_id] = delivery;
        filled.push({
          taskId: group.task.task_id,
          deliveredMs: deliveryTimeMs(delivery),
        });
      }

      if (
        filled.length >= latestResultsMaxSlots ||
        fileCursor === null ||
        fallbackPages >= MAX_FALLBACK_FILE_PAGES
      ) {
        pageItems = undefined;
      } else {
        const nextPage = await call(listSpaceFiles, {
          ...scope,
          limit: 50,
          cursor: fileCursor,
        });
        fallbackPages += 1;
        pageItems = nextPage.items;
        fileCursor = nextPage.items.length > 0 ? nextPage.next_cursor : null;
      }
    }
  }

  return { deliveries, extraGroups };
}

async function readFilesPage(scope: Params, search: FilesSearch) {
  const query = parseFilesQuery(search);
  const [page, answer, tasks, timeZone] = await Promise.all([
    readSpacePage(scope),
    call(listSpaceFiles, {
      ...scope,
      task: query.task,
      name: query.name,
      limit: 50,
    }),
    query.all
      ? Promise.resolve(undefined)
      : call(listTasks, { ...scope, limit: 20 }),
    readFrameTimeZone(),
  ]);

  const readAt = Date.now();
  const scene = {
    namespace: page.namespace.slug,
    spaceId: page.space.id,
    spaceSlug: page.space.slug,
    navigation: page.navigation,
  };
  const { deliveries, extraGroups } =
    !query.all && tasks
      ? await resolveLatestDeliveries({
          scope,
          scene,
          answer,
          tasks,
          nowMs: readAt,
        })
      : { deliveries: {}, extraGroups: [] };

  return {
    kind: "open",
    ...page,
    query,
    answer,
    extraGroups,
    deliveries,
    readAt,
    timeZone,
  } as const;
}

export default async function FilesPage({
  params,
  searchParams,
}: {
  params: Promise<Params>;
  searchParams: Promise<FilesSearch>;
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("files");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [scope, search] = await Promise.all([params, searchParams]);
    return readFilesPage(scope, search);
  });
  if (result.kind === "failed")
    return <SpacePageFailure address={address} detail={result.detail} />;
  if (result.value.kind === "notice") return <LinkNoticePage />;

  const {
    namespace,
    space,
    navigation,
    query,
    answer,
    extraGroups,
    deliveries,
    readAt,
    timeZone,
  } = result.value;
  redirectToCurrentSpace(address, "files", await params, space.slug);

  return (
    <>
      <DrawnNamespace id={namespace.id} address={address} />
      <FilesClient
        key={viewStateKey(namespace.id, space.id)}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        reader={namespace.person_id ?? space.caller_person}
        space={{ name: space.name, role: space.role }}
        query={query}
        first={answer}
        extraGroups={extraGroups.length > 0 ? extraGroups : undefined}
        deliveries={deliveries}
        readAt={readAt}
        timeZone={timeZone}
      />
    </>
  );
}
