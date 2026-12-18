"use client";

import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useRouter } from "next/navigation";
import { useMemo, useState } from "react";

import type { TaskDetail, TaskRequestDetail } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import {
  basedRouteHref,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import {
  TaskPageView,
  type TaskPageViewProps,
} from "../../views/spaces/tasks/task-page/task-page-view";
import { useSpacePanelKept } from "../layouts/space-panel";
import { isSameSpacePanelHref, spaceFileDownloadHref } from "./files-data";
import { FocusedRequestClient } from "./focused-request-client";
import type { FocusedRequestModel } from "./request-projection";
import {
  canActInSpace,
  canCancelTask,
  projectTask,
  waitingHoldAnswer,
  type TaskClock,
  type TaskSpaceAccess,
} from "./task-projection";
import {
  useResultVersions,
  useTaskCancel,
  useTaskDecision,
  useTaskOutline,
} from "./task-session";
import { waitingRequestsForReader } from "./task-request";
import { useTaskReview } from "./use-task-review";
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
  layout,
  scene,
  webBase,
  reader,
  space,
  first,
  waitingRequest,
  waitingRequests,
  focusedRequest,
  clock,
}: {
  layout: "page" | "panel";
  scene: SceneNavigation;
  webBase: string;
  reader: string | undefined;
  space: TaskSpaceAccess;
  first: TaskDetail;
  waitingRequest?: TaskRequestDetail;
  waitingRequests?: Readonly<Record<string, TaskRequestDetail>>;
  focusedRequest?: FocusedRequestModel;
  clock: TaskClock;
}) {
  const router = useRouter();
  const { panelOpen } = useSpacePanelKept();
  const pagePhone = usePhone();
  const panelPhone = useSidePanelPhone();
  const phone = layout === "panel" ? panelPhone : pagePhone;
  const [answered, setAnswered] = useState<TaskDetail>();
  const [selectedRequestId, setSelectedRequestId] = useState<string>();
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>("result");
  const [previewFile, setPreviewFile] = useState<string | null>(null);
  const [chapter, setChapter] = useState<number>();
  const [decisionOpen, setDecisionOpen] = useState(false);
  const [syncedAskKey, setSyncedAskKey] = useState<string>();
  const task = useMemo(() => newestTask(first, answered), [first, answered]);
  const source = {
    webBase,
    namespace: scene.namespace,
    space: scene.spaceSlug,
    task: task.task_id,
  };
  const { checkpoints, historyPage } = useTaskOutline(source, task, setChapter);
  const {
    version,
    selectedChoice,
    resultChoices,
    selectedRow,
    historyRows,
    result,
    versionPage,
    resultsPage,
    onVersionChange,
    onSelectChoice,
    selectLatest,
    applyVerifiedItem,
  } = useResultVersions(source, task, tab);
  const permissions = scene.navigation.permissions;
  const writable = permissions?.has("write_content") ?? false;
  const canAct = writable && canActInSpace(space);
  const allowCheck =
    writable &&
    reader !== undefined &&
    canActInSpace(space) &&
    version === task.result_version &&
    task.result_version > 0;
  const { onTest, checkRecovery, clearCheckRecovery } = useTaskReview(
    source,
    allowCheck,
    task.result_version,
    {
      onVerified: applyVerifiedItem,
      onRefresh: () => {
        router.refresh();
      },
    },
  );
  const canCancel = writable && canCancelTask(task, reader, space);
  const readerHolds = waitingRequestsForReader(task.waiting_requests, reader);
  const activeWaitingRequest =
    readerHolds.length > 0
      ? ((selectedRequestId &&
        readerHolds.some(({ id }) => id === selectedRequestId)
          ? waitingRequests?.[selectedRequestId]
          : undefined) ??
        (waitingRequest &&
        readerHolds.some(({ id }) => id === waitingRequest.id)
          ? (waitingRequests?.[waitingRequest.id] ?? waitingRequest)
          : undefined) ??
        readerHolds.map(({ id }) => waitingRequests?.[id]).find(Boolean))
      : waitingRequest;
  const activeHoldIndex =
    readerHolds.length > 1
      ? Math.max(
          0,
          readerHolds.findIndex(({ id }) => id === activeWaitingRequest?.id),
        )
      : 0;
  const requestPager =
    readerHolds.length > 1
      ? {
          position: activeHoldIndex + 1,
          total: readerHolds.length,
          onPrevious: () => {
            const previous =
              readerHolds[
                (activeHoldIndex + readerHolds.length - 1) % readerHolds.length
              ];
            if (previous) setSelectedRequestId(previous.id);
          },
          onNext: () => {
            const next =
              readerHolds[(activeHoldIndex + 1) % readerHolds.length];
            if (next) setSelectedRequestId(next.id);
          },
        }
      : undefined;
  const cancel = useTaskCancel(source, canCancel, (canceled) => {
    if (canceled) setAnswered(canceled);
    router.refresh();
  });
  const decision = useTaskDecision(
    source,
    canAct,
    waitingHoldAnswer(task, activeWaitingRequest, clock),
    () => {
      router.refresh();
    },
    clock.now,
  );
  const taskHref = sceneRouteHref(webBase, scene, "task", task.key);
  const fullTaskHref = taskHref
    ? (URL.parse(taskHref, webBase)?.href ?? taskHref)
    : undefined;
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
  const requestHref =
    isReleased("focused_view", navigation.released) && fullTaskHref
      ? (requestKey: string) => {
          const target = URL.parse(fullTaskHref, webBase);
          if (!target) return undefined;
          target.searchParams.set("request", requestKey);
          return target.href;
        }
      : undefined;
  const projected = projectTask(task, {
    reader,
    clock,
    checkpoints,
    result,
    selectedRow,
    historyRows,
    waitingRequest: activeWaitingRequest,
    taskHref: fullTaskHref,
    requestHref,
    fileHref: (name) =>
      basedRouteHref(webBase, "file", {
        namespace: scene.namespace,
        space: scene.spaceSlug,
        path: name,
      }),
    fileThumbnail: (file) => spaceFileDownloadHref(webBase, scene, file.id),
    downloadUrl,
  });
  const activeAskKey = projected.scene.ask
    ? `${projected.scene.ask.id}:${String(projected.scene.ask.version ?? "")}`
    : undefined;
  if (activeAskKey !== syncedAskKey) {
    setSyncedAskKey(activeAskKey);
    if (decisionOpen) setDecisionOpen(false);
  }
  return (
    <>
      <TaskPageView
        {...scene}
        {...projected}
        navigation={navigation}
        webBase={webBase}
        taskId={task.task_id}
        taskKey={task.key}
        taskHref={taskHref}
        layout={layout}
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
        resultChoices={resultChoices}
        selectedChoice={selectedChoice}
        onSelectChoice={(choiceKey) => {
          clearCheckRecovery();
          onSelectChoice(choiceKey);
        }}
        versionPage={versionPage}
        resultsPage={resultsPage}
        onVersionChange={(nextVersion) => {
          clearCheckRecovery();
          onVersionChange(nextVersion);
        }}
        tab={tab}
        onTabChange={setTab}
        chapter={chapter}
        onChapterChange={setChapter}
        historyPage={historyPage}
        canAct={canAct}
        canCancelTask={canCancel || cancel.held}
        canAccept={false}
        canRequestReview={false}
        canAnswer={canAct}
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
          if (
            (layout === "panel" || panelOpen) &&
            isSameSpacePanelHref(webBase, scene, href)
          ) {
            router.replace(href, { scroll: false });
          } else {
            router.push(href, { scroll: false });
          }
        }}
        onRetry={() => {
          router.refresh();
        }}
        stale={false}
        reviewers={[]}
        documents={[]}
        planSheet=""
        previewFile={previewFile}
        onPreviewFileChange={setPreviewFile}
        onResultFileChange={noop}
        decisionOpen={decisionOpen}
        onDecisionOpenChange={setDecisionOpen}
        onDialogChange={noop}
        onShowCommentsChange={noop}
        onStepUpChange={noop}
        onLatest={() => {
          clearCheckRecovery();
          selectLatest();
          router.refresh();
        }}
        onVerdict={() => false}
        answerRecord={decision.answerRecord}
        requestPager={requestPager}
        onAnswer={decision.onAnswer}
        onApproval={decision.onApproval}
        onUndoAnswer={decision.onUndoAnswer}
        onReview={noop}
        checkRecovery={checkRecovery}
        onTest={allowCheck ? onTest : undefined}
      />
      <FocusedRequestClient
        variant="drawer"
        model={focusedRequest}
        navigation={navigation}
        phone={phone}
      />
    </>
  );
}
