"use client";

import { useRouter } from "next/navigation";
import { useState } from "react";

import type { TaskDetail } from "../../api/tasks";
import {
  basedRouteHref,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import {
  TaskPageView,
  type TaskPageViewProps,
} from "../../views/spaces/tasks/task-page/task-page-view";
import { spaceFileDownloadHref } from "./files-data";
import {
  canActInSpace,
  canCancelTask,
  projectTask,
  type TaskClock,
  type TaskSpaceAccess,
} from "./task-projection";
import {
  useResultVersions,
  useTaskCancel,
  useTaskOutline,
} from "./task-session";
import { usePhone } from "./use-phone";

const noop = () => {};

/** The task after a cancel, until the page's own read is as new. */
function newestTask(first: TaskDetail, answered: TaskDetail | undefined) {
  return answered &&
    Date.parse(answered.state_changed_at) > Date.parse(first.state_changed_at)
    ? { ...answered, outline: first.outline }
    : first;
}

export function TaskClient({
  scene,
  webBase,
  reader,
  space,
  first,
  clock,
}: {
  scene: SceneNavigation;
  webBase: string;
  reader: string | undefined;
  space: TaskSpaceAccess;
  first: TaskDetail;
  clock: TaskClock;
}) {
  const router = useRouter();
  const phone = usePhone();
  const [answered, setAnswered] = useState<TaskDetail>();
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>("result");
  const [previewFile, setPreviewFile] = useState<string | null>(null);
  const [chapter, setChapter] = useState<number>();
  const task = newestTask(first, answered);
  const source = {
    webBase,
    namespace: scene.namespace,
    space: scene.spaceSlug,
    task: task.task_id,
  };
  const { checkpoints, historyPage } = useTaskOutline(source, task, setChapter);
  const { version, result, versionPage, onVersionChange } = useResultVersions(
    source,
    task,
  );
  const permissions = scene.navigation.permissions;
  const writable = permissions?.has("write_content") ?? false;
  const canCancel = writable && canCancelTask(task, reader, space);
  const cancel = useTaskCancel(source, canCancel, (canceled) => {
    if (canceled) setAnswered(canceled);
    router.refresh();
  });
  const navigation =
    cancel.held && !writable
      ? {
          ...scene.navigation,
          permissions: new Set([...(permissions ?? []), "write_content"]),
        }
      : scene.navigation;
  const downloadUrl = (fileId: string) => {
    const base = webBase.replace(/\/+$/u, "");
    const params = new URLSearchParams({
      namespace: scene.namespace,
      space: scene.spaceSlug,
      file: fileId,
    });
    return { url: `${base}/web/file-content?${params.toString()}` };
  };
  return (
    <TaskPageView
      {...scene}
      {...projectTask(task, {
        reader,
        clock,
        checkpoints,
        result,
        fileHref: (name) =>
          basedRouteHref(webBase, "file", {
            namespace: scene.namespace,
            space: scene.spaceSlug,
            path: name,
          }),
        fileThumbnail: (file) => spaceFileDownloadHref(webBase, scene, file.id),
        downloadUrl,
      })}
      navigation={navigation}
      webBase={webBase}
      taskId={task.task_id}
      taskKey={task.key}
      taskHref={sceneRouteHref(webBase, scene, "task", task.key)}
      layout="page"
      device={phone ? "phone" : "desktop"}
      availability="ready"
      version={version}
      latestVersion={task.result_version}
      resultVersions={
        task.state === "planned"
          ? undefined
          : Array.from(
              { length: task.result_version },
              (_, index) => task.result_version - index,
            )
      }
      versionPage={versionPage}
      onVersionChange={onVersionChange}
      tab={tab}
      onTabChange={setTab}
      chapter={chapter}
      onChapterChange={setChapter}
      historyPage={historyPage}
      canAct={writable && canActInSpace(space)}
      canCancelTask={canCancel || cancel.held}
      canAccept={false}
      canRequestReview={false}
      canAnswer={false}
      canDecideResult={false}
      mode={cancel.open ? "cancel" : "ask"}
      onModeChange={(mode) => {
        cancel.setOpen(mode === "cancel");
      }}
      cancelPending={cancel.pending}
      cancelPreview={cancel.preview}
      cancelError={cancel.error}
      cancelRefused={cancel.refused}
      onCancel={cancel.onCancel}
      navigate={(href) => {
        router.push(href);
      }}
      onRetry={() => {
        router.refresh();
      }}
      stale={false}
      earlierVerdicts={[]}
      reviewers={[]}
      documents={[]}
      planSheet=""
      previewFile={previewFile}
      onPreviewFileChange={setPreviewFile}
      onResultFileChange={noop}
      onDecisionOpenChange={noop}
      onDialogChange={noop}
      onShowCommentsChange={noop}
      onStepUpChange={noop}
      onLatest={noop}
      onVerdict={() => false}
      onAnswer={noop}
      onUndoAnswer={noop}
      onReview={noop}
    />
  );
}
