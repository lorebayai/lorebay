import { host } from "@host";
import { notFound } from "next/navigation";

import { getPersonRequest } from "../../api/requests";
import { getTaskRequest, readTask } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readFrameTimeZone } from "../../server/frame";
import { gate } from "../../server/gate";
import { viewStateKey } from "../../shell/route-navigation";
import { DrawnNamespace } from "../layouts/current-namespace";
import LinkNoticePage from "./link-notice";
import { words, type Search } from "./query-values";
import { guardedRead } from "./read-guard";
import {
  isSupportedFocusedRequest,
  projectFocusedRequest,
} from "./request-projection";
import {
  readSpacePage,
  redirectToCurrentSpace,
  SpacePageFailure,
} from "./space-page";
import { TaskClient } from "./task-client";
import { TaskPanelFailure } from "./task-panel-error";
import { readTaskWaitingRequests } from "./task-request";

export type TaskParams = { namespace: string; space: string; key: string };

async function readTaskPage(
  { namespace, space, key }: TaskParams,
  focusedParam: string | undefined,
) {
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
  const focusedKey =
    focusedParam && isReleased("focused_view", page.navigation.released)
      ? focusedParam
      : undefined;
  if (
    focusedKey &&
    !getPersonRequest.input.shape.request.safeParse(focusedKey).success
  ) {
    notFound();
  }
  const [{ waitingRequest, waitingRequests }, focusedRaw] = await Promise.all([
    readTaskWaitingRequests(
      {
        namespace: page.namespace.slug,
        space: task.space.slug,
        task,
        reader: page.namespace.person_id,
        focused: focusedKey,
      },
      (input) => call(getTaskRequest, input).catch(() => undefined),
    ),
    focusedKey
      ? call(getPersonRequest, {
          namespace: page.namespace.slug,
          space: task.space.slug,
          request: focusedKey,
        }).catch((error: unknown) => {
          if (
            error instanceof WebApiError &&
            error.kind === "problem" &&
            (error.code === "not_found.generic" ||
              error.status === 404 ||
              error.status === 403)
          ) {
            return null;
          }
          throw error;
        })
      : undefined,
  ]);
  if (focusedKey && !focusedRaw) notFound();
  if (
    focusedRaw &&
    ((focusedRaw.space && focusedRaw.space.id !== task.space.id) ||
      focusedRaw.task?.task_id !== task.task_id)
  ) {
    notFound();
  }
  if (
    focusedRaw &&
    focusedRaw.kind !== "result" &&
    !isSupportedFocusedRequest(focusedRaw)
  ) {
    notFound();
  }
  const now = Date.now();
  const focusedRequest =
    focusedRaw && isSupportedFocusedRequest(focusedRaw)
      ? projectFocusedRequest(focusedRaw, {
          webBase: host.bases.web,
          now,
          timeZone,
          namespace: page.namespace.slug,
          reader: page.namespace.person_id,
        })
      : undefined;
  return {
    kind: "open",
    ...page,
    task,
    waitingRequest,
    waitingRequests,
    focusedRequest,
    clock: { now, timeZone },
  } as const;
}

export default function TaskPage({
  params,
  searchParams,
}: {
  params: Promise<TaskParams>;
  searchParams?: Promise<Search>;
}) {
  return (
    <TaskRoute params={params} searchParams={searchParams} layout="page" />
  );
}

export async function TaskRoute({
  params,
  searchParams,
  layout,
}: {
  params: Promise<TaskParams>;
  searchParams?: Promise<Search>;
  layout: "page" | "panel";
}) {
  const address = await requestAddress();
  const result = await guardedRead(address, async () => {
    const access = await gate("task");
    if (access.kind === "notice") return { kind: "notice" } as const;
    const [resolvedParams, resolvedSearch] = await Promise.all([
      params,
      searchParams,
    ]);
    return readTaskPage(resolvedParams, words(resolvedSearch?.request));
  });
  if (result.kind === "failed")
    return layout === "panel" ? (
      <TaskPanelFailure detail={result.detail} />
    ) : (
      <SpacePageFailure address={address} detail={result.detail} />
    );
  if (result.value.kind === "notice") return <LinkNoticePage />;
  const {
    namespace,
    space,
    navigation,
    task,
    waitingRequest,
    waitingRequests,
    focusedRequest,
    clock,
  } = result.value;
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
        waitingRequests={waitingRequests}
        focusedRequest={focusedRequest}
        clock={clock}
      />
    </>
  );
}
