import { host } from "@host";
import { notFound } from "next/navigation";

import { getTaskRequest, readTask } from "../../api/tasks";
import { requestAddress } from "../../server/address";
import { call } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { guardedRead } from "./read-guard";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";
import { TaskClient } from "./task-client";
import { TaskPanelFailure } from "./task-panel-error";
import { oldestWaitingRequest } from "./task-projection";

export type TaskParams = { namespace: string; space: string; key: string };

async function readTaskPage({ namespace, space, key }: TaskParams) {
  const [page, task, timeZone] = await Promise.all([
    readSpacePage({ namespace, space }),
    call(readTask, {
      namespace,
      space,
      task: key,
      include_outline: true,
      limit: 20,
    }),
    readFrameTimeZone(),
  ]);
  if (task.space.id !== page.space.id) notFound();
  const oldest =
    task.state === "waiting"
      ? oldestWaitingRequest(task.waiting_requests)
      : undefined;
  const waitingRequest =
    oldest && oldest.waits_on?.id === page.namespace.person_id
      ? await call(getTaskRequest, {
          namespace: page.namespace.slug,
          space: task.space.slug,
          request: oldest.id,
        }).catch(() => undefined)
      : undefined;
  return {
    kind: "open",
    ...page,
    task,
    waitingRequest,
    clock: { now: Date.now(), timeZone },
  } as const;
}

export default function TaskPage({ params }: { params: Promise<TaskParams> }) {
  return <TaskRoute params={params} layout="page" />;
}

export async function TaskRoute({
  params,
  layout,
}: {
  params: Promise<TaskParams>;
  layout: "page" | "panel";
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("task");
    if (access.kind === "notice") return { kind: "notice" } as const;
    return readTaskPage(await params);
  });
  if (result.kind === "failed")
    return layout === "panel" ? (
      <TaskPanelFailure detail={result.detail} />
    ) : (
      <SpacePageFailure address={address} detail={result.detail} />
    );
  if (result.value.kind === "notice") return <LinkNoticePage />;
  const { namespace, space, navigation, task, waitingRequest, clock } =
    result.value;
  redirectToCurrentSpace(address, "task", await params, space.slug);
  return (
    <>
      {layout === "page" && (
        <DrawnNamespace id={namespace.id} address={address} />
      )}
      <TaskClient
        key={viewStateKey(namespace.id, space.id, task.task_id)}
        layout={layout}
        scene={{
          namespace: namespace.slug,
          spaceId: space.id,
          spaceSlug: space.slug,
          navigation,
        }}
        webBase={host.bases.web}
        reader={namespace.person_id}
        space={{ role: space.role }}
        first={task}
        waitingRequest={waitingRequest}
        clock={clock}
      />
    </>
  );
}
