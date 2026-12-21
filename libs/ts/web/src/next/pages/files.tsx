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
  latestDelivery,
  type LatestDelivery,
  spaceFileHref,
  taskDeliveryFromRecord,
  type FilesAnswer,
  type FilesSearch,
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
  return call(readTask, {
    ...scope,
    task,
    include_results: true,
    limit: 1,
  }).catch((error: unknown) => {
    if (isMissingError(error)) return undefined;
    throw error;
  });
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
}): Promise<LatestDelivery[]> {
  if (spaceFileHref(host.bases.web, scene, "F-1") === undefined) return [];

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

  const deliveries: LatestDelivery[] = [];
  const evaluated = new Set<string>();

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
      deliveredMs: number;
    }[] = [];
    for (const task of taskById.values()) {
      if (evaluated.has(task.task_id)) continue;
      const delivery = taskDeliveryFromRecord(task);
      if (!delivery) continue;
      candidates.push({
        task,
        deliveredMs: deliveryTimeMs(delivery),
      });
    }
    candidates.sort(
      (a, b) =>
        b.deliveredMs - a.deliveredMs ||
        a.task.task_id.localeCompare(b.task.task_id),
    );
    deliveries.sort((a, b) => deliveryTimeMs(b) - deliveryTimeMs(a));

    const fifthFilled = deliveries[latestResultsMaxSlots - 1];
    const top = candidates[0];
    const canMoreDoneBeatCutoff =
      doneCursor !== null &&
      donePages < MAX_TASK_GROUP_PAGES &&
      (!fifthFilled || lastDoneMs > deliveryTimeMs(fifthFilled));
    const canCandidateBeatCutoff =
      top !== undefined &&
      (!fifthFilled || top.deliveredMs > deliveryTimeMs(fifthFilled));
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
      Math.max(1, latestResultsMaxSlots - deliveries.length),
    );
    for (const entry of batch) evaluated.add(entry.task.task_id);

    const details = await mapConcurrent(batch, READ_CONCURRENCY, ({ task }) =>
      readOptionalTask(scope, task.key),
    );
    for (const detail of details) {
      const delivery = detail && latestDelivery(detail);
      if (delivery) deliveries.push(delivery);
    }
  }

  deliveries.sort((a, b) => deliveryTimeMs(b) - deliveryTimeMs(a));
  const fifthFilled = deliveries[latestResultsMaxSlots - 1];
  const sevenDayCutoffMs = nowMs - DONE_WINDOW_MS + DONE_WINDOW_BUFFER_MS;
  // `listTasks` drops `done` tasks older than 7 days; inspect file pages when slots remain open.
  if (
    deliveries.length < latestResultsMaxSlots ||
    (fifthFilled !== undefined &&
      deliveryTimeMs(fifthFilled) < sevenDayCutoffMs)
  ) {
    let pageItems: readonly FileGroup[] | undefined = answer.items;
    let fileCursor: string | null = answer.next_cursor;
    let fallbackPages = 0;

    while (pageItems !== undefined) {
      const candidates = pageItems.filter(
        ({ task, files }) =>
          !evaluated.has(task.task_id) &&
          files.some((file) => !file.link && file.role === "requested"),
      );
      for (const { task } of candidates) evaluated.add(task.task_id);
      const extras = await mapConcurrent(
        candidates,
        READ_CONCURRENCY,
        ({ task }) => readOptionalTask(scope, task.key),
      );
      for (const detail of extras) {
        const delivery = detail && latestDelivery(detail);
        if (delivery) deliveries.push(delivery);
      }

      if (
        deliveries.length >= latestResultsMaxSlots ||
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

  return deliveries;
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
  const deliveries =
    !query.all && tasks
      ? await resolveLatestDeliveries({
          scope,
          scene,
          answer,
          tasks,
          nowMs: readAt,
        })
      : [];

  return {
    kind: "open",
    ...page,
    query,
    answer,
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
        deliveries={deliveries}
        readAt={readAt}
        timeZone={timeZone}
      />
    </>
  );
}
