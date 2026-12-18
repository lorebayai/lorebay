import { host } from "@host";

import { listSpaceFiles } from "../../api/files";
import { listTasks, readTask } from "../../api/tasks";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import { FilesClient } from "./files-client";
import {
  parseFilesQuery,
  selectLatestFileTarget,
  taskDeliveryFromRecord,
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

  const deliveries: Record<string, TaskDelivery> = {};
  if (!query.all && tasks) {
    const scene = {
      namespace: page.namespace.slug,
      spaceId: page.space.id,
      spaceSlug: page.space.slug,
      navigation: page.navigation,
    };
    const candidates = answer.items.filter(
      (group) =>
        selectLatestFileTarget(host.bases.web, scene, group) !== undefined,
    );
    const byId = new Map(tasks.items.map((item) => [item.task_id, item]));
    const missing = candidates.filter(({ task }) => !byId.has(task.task_id));
    const extras = missing.length
      ? await Promise.all(
          missing.map(({ task }) =>
            call(readTask, { ...scope, task: task.key }).catch(() => undefined),
          ),
        )
      : [];
    const extrasById = new Map(
      extras.flatMap((item) => (item ? [[item.task_id, item] as const] : [])),
    );
    for (const group of candidates) {
      const record =
        byId.get(group.task.task_id) ?? extrasById.get(group.task.task_id);
      if (!record) continue;
      const delivery = taskDeliveryFromRecord(record);
      if (delivery) deliveries[group.task.task_id] = delivery;
    }
  }

  return {
    kind: "open",
    ...page,
    query,
    answer,
    deliveries,
    readAt: Date.now(),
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
