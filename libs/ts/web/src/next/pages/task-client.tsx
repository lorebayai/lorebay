"use client";

import { Notice } from "@lorebay/ui/notice";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { agentName } from "../../agent-name";
import { useTranslations } from "#translator";
import { useSidePanelPhone } from "@lorebay/ui/side-panel";
import { useRouter } from "next/navigation";
import {
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  type ReactNode,
} from "react";

import type {
  TaskDetail,
  TaskRequestDetail,
  VerdictTaskResult,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import type { Translate } from "@lorebay/ui/messages";
import {
  notMeRequestAction,
  readTaskRequestStatusAction,
} from "../actions/request";
import { questionWithdrawnLine } from "./request-projection";
import { markTaskOpenedAction } from "../actions/task";
import {
  TakeBackDialog,
  useNotMeMessages,
} from "../../views/spaces/requests/take-back-dialog";
import { refreshErrorCodes } from "./request-decision";
import { standingVerdict } from "./task-review";
import { useTaskSponsorQuestion } from "./task-sponsor-question";
import { OpenedSignal, Opening } from "../../shell/opening";
import {
  allowedRouteHref,
  basedRouteHref,
  sceneRouteHref,
  type SceneNavigation,
} from "../../shell/route-navigation";
import { useAppRefresh } from "../../shell/navigation";
import {
  TaskPageView,
  type TaskPageViewProps,
} from "../../views/spaces/tasks/task-page/task-page-view";
import type {
  Mode,
  TaskGoalOption,
  Verdict,
} from "../../views/spaces/tasks/task-page/use-task";
import { useSpacePanelKept } from "../layouts/space-panel";
import { isSameSpacePanelHref, spaceFileHref } from "./files-data";
import { FocusedRequestClient } from "./focused-request-client";
import type { FocusedRequestModel } from "./request-projection";
import {
  canActInSpace,
  canCancelTask,
  canFileTask,
  projectTask,
  waitingHoldEntry,
  type InitialHold,
  type TaskClock,
  type TaskSpaceAccess,
  isTaskSponsor,
} from "./task-projection";
import {
  useResultVersions,
  useTaskCancel,
  useTaskDecision,
  useTaskFiling,
  useTaskOutline,
} from "./task-session";
import { projectReading } from "./task-reading";
import { waitingRequestsForReader } from "./task-request";
import { taskFileContentUrl, useTaskFiles } from "./task-texts";
import { useTaskReview } from "./use-task-review";
import { listedUpload, useTaskUploads } from "./use-task-uploads";
import { usePhone } from "./use-phone";
import { useReadOnReturn } from "./use-read-on-return";
import { taskOfferFact } from "./task-offer";
import { useTaskOffer } from "./task-offer-client";
import type { OfferPerson, OfferTaker } from "./task-offer-data";
import {
  OfferCheckFailed,
  claimOfferAction,
} from "../../views/spaces/tasks/task-page/offer-claim";

const noop = () => {};

/** The task after a cancel, until the page's own read is as new. */
function newestTask(first: TaskDetail, answered: TaskDetail | undefined) {
  return answered &&
    Date.parse(answered.state_changed_at) > Date.parse(first.state_changed_at)
    ? { ...answered, outline: first.outline }
    : first;
}

function applyVerdictOverride(
  task: TaskDetail,
  verdict: VerdictTaskResult | undefined,
): TaskDetail {
  if (
    !verdict ||
    verdict.task_id !== task.task_id ||
    verdict.version !== task.result_version ||
    task.state !== "done" ||
    verdict.review_revision <= (task.review_revision ?? -1)
  ) {
    return task;
  }
  return {
    ...task,
    review: verdict.review,
    review_words: verdict.review_words,
    review_revision: verdict.review_revision,
    review_reason: verdict.verdict.reason,
    return_tag:
      verdict.review === "changes_requested" ? verdict.verdict.tag : null,
    return_reason:
      verdict.review === "changes_requested" ? verdict.verdict.reason : null,
    review_request: null,
    verdicts: [
      verdict.verdict,
      ...task.verdicts.filter(({ id }) => id !== verdict.verdict.id),
    ],
  };
}

export function TaskClient({
  layout,
  namespaceId,
  accountId,
  scene,
  webBase,
  reader,
  space,
  first,
  waitingRequest,
  waitingRequests,
  focusedRequest,
  verdictNotMe,
  filingGoals = [],
  offerPeople,
  offerTaker,
  offerConnect,
  clock,
}: {
  layout: "page" | "panel";
  namespaceId: string;
  accountId?: string;
  scene: SceneNavigation;
  webBase: string;
  reader: string | undefined;
  space: TaskSpaceAccess;
  first: TaskDetail;
  waitingRequest?: TaskRequestDetail;
  waitingRequests?: Readonly<Record<string, TaskRequestDetail>>;
  focusedRequest?: FocusedRequestModel;
  verdictNotMe?: { requestId: string; decisionId: string };
  filingGoals?: readonly TaskGoalOption[];
  offerPeople?: readonly OfferPerson[];
  offerTaker?: OfferTaker["kind"];
  offerConnect?: ReactNode;
  clock: TaskClock;
}) {
  const t = useTranslations();
  const notMeMessages = useNotMeMessages();
  const router = useRouter();
  const refresh = useAppRefresh();
  const { panelOpen } = useSpacePanelKept();
  const pagePhone = usePhone();
  const panelPhone = useSidePanelPhone();
  const phone = layout === "panel" ? panelPhone : pagePhone;
  const [answered, setAnswered] = useState<TaskDetail>();
  const [goalOverride, setGoalOverride] = useState<{
    base: TaskDetail;
    goal: TaskGoalOption | null;
  }>();
  const [selectedRequestId, setSelectedRequestId] = useState<string>();
  const [verdictOverride, setVerdictOverride] = useState<VerdictTaskResult>();
  const [tab, setTab] = useState<TaskPageViewProps["tab"]>("result");
  const [detailsOpen, setDetailsOpen] = useState(false);
  const pinnedForNotMeRef = useRef<string | undefined>(undefined);
  const [previewFile, setPreviewFile] = useState<string | null>(null);
  const [resultFile, setResultFile] = useState<string>();
  const [chapter, setChapter] = useState<number>();
  const [mode, setMode] = useState<Mode>("ask");
  const [dialog, setDialog] = useState<Verdict | null>(null);
  const [decisionOpen, setDecisionOpen] = useState(false);
  const [syncedAskKey, setSyncedAskKey] = useState<string>();
  const [takenBackDecision, setTakenBackDecision] = useState<string>();
  const [detailsDecisionId, setDetailsDecisionId] = useState<string>();
  const [checkedDetailsDecisionId, setCheckedDetailsDecisionId] =
    useState<string>();
  const [notMePreview, setNotMePreview] = useState<{ items: unknown[] }>();
  const [notMePending, setNotMePending] = useState(false);
  const [notMeError, setNotMeError] = useState<{
    messageKey?: Parameters<Translate>[0];
    detail?: string;
  }>();
  const [notMeDialogOutcome, setNotMeDialogOutcome] = useState<
    | { kind: "refused" }
    | {
        kind: "failed";
        messageKey?: Parameters<Translate>[0];
        detail?: string;
      }
  >();
  const baseTask = useMemo(
    () => newestTask(first, answered),
    [first, answered],
  );
  const task = useMemo(() => {
    const withVerdict = applyVerdictOverride(baseTask, verdictOverride);
    if (goalOverride && goalOverride.base === first) {
      return {
        ...withVerdict,
        goal: goalOverride.goal,
      };
    }
    return withVerdict;
  }, [baseTask, first, goalOverride, verdictOverride]);
  const finished = task.state === "done";
  // A closed side panel keeps its task mounted.
  const onScreen = layout === "page" || panelOpen;
  // Opening a finished task reads its results, which New for you and the Tasks list go by.
  // A result can reach the Inbox after the page opened; its hint rereads `first`.
  useEffect(() => {
    if (!finished || !onScreen) return;
    // A background tab is not on screen until it is shown.
    const mark = () => {
      if (document.visibilityState !== "visible") return;
      document.removeEventListener("visibilitychange", mark);
      void markTaskOpenedAction({
        namespaceId,
        task: task.task_id,
      }).then((marked) => {
        if (marked.ok && marked.value > 0) refresh();
      });
    };
    document.addEventListener("visibilitychange", mark);
    mark();
    return () => {
      document.removeEventListener("visibilitychange", mark);
    };
  }, [finished, first, namespaceId, onScreen, refresh, task.task_id]);
  const target = {
    namespace: namespaceId,
    space: scene.spaceId,
    task: task.task_id,
  };
  const source = { ...target, webBase };
  const { checkpoints, historyPage } = useTaskOutline(source, task, setChapter);
  const {
    version,
    isCurrentVersion,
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
    pinVersion,
    applyVerifiedItem,
  } = useResultVersions(
    source,
    task,
    detailsOpen || chapter !== undefined || Boolean(verdictNotMe)
      ? "details"
      : tab,
    clock.timeZone,
  );
  const completed = selectedRow !== undefined || task.state === "done";
  const shown = result;
  const fileVersion = version > 0 ? version : undefined;
  const fileData = useTaskFiles(source, fileVersion, task);
  const shownResult = shown && {
    ...shown,
    deliverables: fileData?.result?.deliverables ?? [],
    open:
      fileData?.result?.open ?? shown.open.filter(({ passage }) => !passage),
  };
  const maker = selectedRow?.agent_name
    ? selectedRow
    : task.agent_name
      ? task
      : undefined;
  const read =
    completed && shownResult && fileData
      ? projectReading({
          result: shownResult,
          texts: fileData.texts,
          agent: maker?.agent_name
            ? agentName(t, maker.agent_name, maker.agent_sponsor, reader)
            : task.person,
          harness: maker?.agent_vendor?.name,
        })
      : undefined;
  const permissions = scene.navigation.permissions;
  const writable =
    !space.closed && (permissions?.has("write_content") ?? false);
  const canAct = writable && canActInSpace(space);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const canAdd =
    layout === "page" &&
    Boolean(accountId) &&
    canAct &&
    isCurrentVersion &&
    task.state !== "failed" &&
    task.state !== "canceled" &&
    isReleased("web", scene.navigation.released) &&
    isReleased("web_uploads", scene.navigation.released) &&
    isReleased("uploads", scene.navigation.released) &&
    isReleased("space_pages", scene.navigation.released);
  const uploads = useTaskUploads({
    webBase,
    namespaceId,
    spaceId: scene.spaceId,
    taskId: task.task_id,
    accountId,
    canAdd,
    onRefresh: refresh,
  });
  const offer = useTaskOffer(source, refresh, canAct);
  const allowCheck =
    writable &&
    reader !== undefined &&
    canActInSpace(space) &&
    version === task.result_version &&
    task.result_version > 0;
  const canCancel = writable && canCancelTask(task, reader, space);
  const canFile = writable && canFileTask(task, reader, space);
  const readerHolds = useMemo(
    () =>
      waitingRequestsForReader(task.waiting_requests, reader).filter(({ id }) =>
        Boolean(waitingRequests?.[id]),
      ),
    [task.waiting_requests, reader, waitingRequests],
  );
  const [heldQuestion, setHeldQuestion] = useState<{
    taskId: string;
    detail: TaskRequestDetail;
    askedAt: string;
    blocking: boolean;
    key?: string | null;
    closed?: { state: "withdrawn"; line: string };
  }>();
  const liveWaitingRequest =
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
  const heldForTask =
    heldQuestion?.taskId === task.task_id ? heldQuestion : undefined;
  const heldWaitingItem = heldForTask
    ? task.waiting_requests.find(({ id }) => id === heldForTask.detail.id)
    : undefined;
  const heldStillWaiting = Boolean(heldWaitingItem);
  const pinnedQuestion =
    !completed &&
    heldForTask &&
    (!heldStillWaiting || heldForTask.closed?.state === "withdrawn")
      ? heldForTask
      : undefined;
  const activeWaitingRequest = pinnedQuestion
    ? pinnedQuestion.detail
    : liveWaitingRequest;
  const pagerIds =
    pinnedQuestion?.closed?.state === "withdrawn" &&
    !readerHolds.some(({ id }) => id === pinnedQuestion.detail.id)
      ? [pinnedQuestion.detail.id, ...readerHolds.map(({ id }) => id)]
      : readerHolds.map(({ id }) => id);
  const activeHoldIndex =
    pagerIds.length > 1
      ? Math.max(
          0,
          pagerIds.findIndex((id) => id === activeWaitingRequest?.id),
        )
      : 0;
  const requestPager =
    !completed && pagerIds.length > 1
      ? {
          position: activeHoldIndex + 1,
          total: pagerIds.length,
          onPrevious: () => {
            const previous =
              pagerIds[
                (activeHoldIndex + pagerIds.length - 1) % pagerIds.length
              ];
            if (previous) {
              setHeldQuestion(undefined);
              setSelectedRequestId(previous);
              setSyncedAskKey(previous);
            }
          },
          onNext: () => {
            const next = pagerIds[(activeHoldIndex + 1) % pagerIds.length];
            if (next) {
              setHeldQuestion(undefined);
              setSelectedRequestId(next);
              setSyncedAskKey(next);
            }
          },
        }
      : undefined;
  const initialHolds = useMemo(() => {
    const seen = new Set<string>();
    const items: InitialHold[] = [];
    const candidates = [
      ...readerHolds.map(({ id }) => waitingRequests?.[id]),
      activeWaitingRequest,
    ];
    for (const candidate of candidates) {
      if (!candidate || seen.has(candidate.id)) continue;
      seen.add(candidate.id);
      const entry = waitingHoldEntry(t, task, candidate, clock);
      if (entry) items.push(entry);
    }
    return items;
  }, [t, task, readerHolds, activeWaitingRequest, waitingRequests, clock]);
  const cancel = useTaskCancel(
    source,
    canCancel,
    Boolean(space.closed),
    (canceled) => {
      if (canceled) setAnswered(canceled);
      refresh();
    },
  );
  const filing = useTaskFiling(source, canFile, (updated) => {
    if (updated) {
      setGoalOverride({
        base: first,
        goal: updated.goal ?? null,
      });
    }
    refresh();
  });
  const decision = useTaskDecision(
    source,
    canAct,
    activeWaitingRequest?.id,
    initialHolds,
    refresh,
    clock.timeZone,
    reader,
    waitingRequests,
    Object.values(waitingRequests ?? {}).flatMap(({ id, status }) =>
      status === "pending" ? [id] : [],
    ),
    (id, detail) => {
      setHeldQuestion((current) => {
        if (current?.detail.id === id) {
          return { ...current, closed: { state: "withdrawn", line: detail } };
        }
        const entry = waitingRequests?.[id];
        const waiting = task.waiting_requests.find((item) => item.id === id);
        if (!entry || !waiting) return current;
        return {
          taskId: task.task_id,
          detail: entry,
          askedAt: waiting.asked_at,
          blocking: waiting.blocking,
          key: waiting.key,
          closed: { state: "withdrawn", line: detail },
        };
      });
    },
  );
  const taskHref = sceneRouteHref(webBase, scene, "task", task.key);
  const fullTaskHref = taskHref
    ? (URL.parse(taskHref, webBase)?.href ?? taskHref)
    : undefined;
  const navigation = scene.navigation;
  const downloadUrl = (fileId: string, version?: number) => {
    return version === undefined
      ? undefined
      : { url: taskFileContentUrl(source, fileId, version).href };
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
  const offerInbox = basedRouteHref(webBase, "inbox");
  const offerHref = task.offer
    ? (requestHref?.(task.offer.key) ??
      (offerInbox &&
        allowedRouteHref(
          webBase,
          navigation,
          `${offerInbox}?${new URLSearchParams({ namespace: namespaceId, request: task.offer.request_id })}`,
          "inbox",
        )))
    : undefined;
  const shortLink = allowedRouteHref(
    webBase,
    navigation,
    task.short_link ?? undefined,
    "task_link",
    { spaceId: task.space.id },
  );
  const taker =
    canAct &&
    task.offering === "by_hand" &&
    task.state === "planned" &&
    task.offer?.taken === true &&
    task.offer.to.id === reader &&
    first.offer?.request_id === task.offer.request_id;
  // Hiding the page unmounts the connection card until task files load again.
  useReadOnReturn(onScreen && taker && offerTaker === "connect", refresh);
  const claim =
    taker && offerTaker === "copy"
      ? claimOfferAction(
          t,
          { key: task.key, id: task.task_id, spaceId: task.space.id },
          shortLink,
        )
      : undefined;
  const projected = projectTask(task, {
    t,
    reader,
    space,
    writable,
    clock,
    checkpoints,
    result: shownResult,
    selectedRow,
    historyRows,
    files: completed || version === 0 ? (fileData?.files ?? []) : [],
    waitingRequest: activeWaitingRequest,
    heldWaiting: pinnedQuestion
      ? {
          id: pinnedQuestion.detail.id,
          asked_at: pinnedQuestion.askedAt,
          blocking: pinnedQuestion.blocking,
          key: pinnedQuestion.key,
        }
      : undefined,
    offerFact: taskOfferFact(t, task, clock, offerHref),
    taskHref: fullTaskHref,
    requestHref,
    linkHrefs: {
      task: (key) => sceneRouteHref(webBase, scene, "task", key),
      knowledge: (path) =>
        basedRouteHref(webBase, "knowledge", {
          namespace: scene.namespace,
          space: scene.spaceSlug,
          path,
        }),
    },
    fileHref: (fileId, version) =>
      spaceFileHref(webBase, scene, fileId, version),
    fileThumbnail: (file) => downloadUrl(file.id, file.version)?.url,
    downloadUrl,
    placedNotes: read?.placed,
    documents: read?.documents,
  });
  const visibleFileIds = new Set(projected.files.map(({ id }) => id));
  const retireUploads = uploads.retire;
  useEffect(() => {
    if (!fileData?.files.length) return;
    retireUploads(new Set(fileData.files.map(({ id }) => id)));
  }, [fileData, retireUploads, uploads.rows]);
  const uploadRows = uploads.rows.filter(
    (row) => !listedUpload(row, visibleFileIds),
  );
  const adding =
    isCurrentVersion && (canAdd || uploadRows.length > 0)
      ? {
          onChoose: canAdd
            ? () => {
                fileInputRef.current?.click();
              }
            : undefined,
          onDrop: canAdd
            ? (files: File[]) => {
                uploads.add(files);
              }
            : undefined,
          rows: uploadRows,
          onRetry: canAdd ? uploads.retry : undefined,
          onDismiss: uploads.dismiss,
          onRefresh: refresh,
        }
      : undefined;
  const review = useTaskReview(
    source,
    allowCheck,
    task.result_version,
    version,
    {
      liveResult: projected.liveResult,
      onVerified: applyVerifiedItem,
      onVerdictApplied: (applied) => {
        setVerdictOverride(applied);
      },
      onVersionChanged: (fromVersion) => {
        if (fromVersion > 0) pinVersion(fromVersion);
      },
      onRefresh: refresh,
    },
  );
  const versionConflict = review.conflict;
  const staleVersion =
    versionConflict?.kind === "version_changed" &&
    versionConflict.fromVersion === version
      ? versionConflict
      : undefined;
  const newerResultVersion =
    task.result_version > version ? task.result_version : undefined;
  const latestVersion = staleVersion
    ? newerResultVersion
    : task.result_version > 0
      ? task.result_version
      : undefined;
  const activeAskKey = projected.scene.ask
    ? projected.scene.ask.kind === "verdict"
      ? `${projected.scene.ask.id}:${String(projected.scene.ask.version ?? "")}`
      : projected.scene.ask.id
    : undefined;
  const liveWaitingItem = liveWaitingRequest
    ? task.waiting_requests.find(({ id }) => id === liveWaitingRequest.id)
    : undefined;
  const liveQuestion =
    !completed && liveWaitingRequest?.kind === "question" && liveWaitingItem
      ? liveWaitingRequest
      : undefined;
  if (heldQuestion && heldQuestion.taskId !== task.task_id) {
    setHeldQuestion(undefined);
  } else if (
    liveQuestion &&
    liveWaitingItem &&
    !pinnedQuestion &&
    (!heldForTask ||
      (selectedRequestId === liveQuestion.id &&
        heldForTask.detail.id !== liveQuestion.id) ||
      (heldForTask.detail.id === liveQuestion.id &&
        heldForTask.detail !== liveQuestion))
  ) {
    setHeldQuestion({
      taskId: task.task_id,
      detail: liveQuestion,
      askedAt: liveWaitingItem.asked_at,
      blocking: liveWaitingItem.blocking,
      key: liveWaitingItem.key,
      closed:
        heldForTask?.detail.id === liveQuestion.id
          ? heldForTask.closed
          : undefined,
    });
  }
  const missingQuestionId =
    !completed &&
    heldForTask &&
    !heldStillWaiting &&
    heldForTask.closed?.state !== "withdrawn"
      ? heldForTask.detail.id
      : undefined;
  const resolveMissingQuestion = useEffectEvent(
    (
      id: string,
      status: string,
      record: Parameters<typeof questionWithdrawnLine>[1],
    ) => {
      if (status === "withdrawn") {
        const line = questionWithdrawnLine(t, record);
        setHeldQuestion((current) =>
          current?.detail.id === id
            ? {
                ...current,
                closed: {
                  state: "withdrawn",
                  line: line ?? current.closed?.line ?? "",
                },
              }
            : current,
        );
      } else {
        setHeldQuestion((current) =>
          current?.detail.id === id ? undefined : current,
        );
      }
    },
  );
  useEffect(() => {
    if (!missingQuestionId) return;
    let active = true;
    void readTaskRequestStatusAction({
      namespace: source.namespace,
      space: source.space,
      request: missingQuestionId,
    }).then((result) => {
      if (!active || !result.ok) return;
      resolveMissingQuestion(
        result.value.id,
        result.value.status,
        result.value,
      );
    });
    return () => {
      active = false;
    };
  }, [missingQuestionId, first, source.namespace, source.space]);
  const shownProjected =
    pinnedQuestion?.closed?.state === "withdrawn" &&
    projected.scene.ask?.id === pinnedQuestion.detail.id
      ? {
          ...projected,
          scene: {
            ...projected.scene,
            ask: {
              ...projected.scene.ask,
              canDecide: false,
              withdrawnLine: pinnedQuestion.closed.line,
              onDismissWithdrawn: () => {
                setHeldQuestion(undefined);
              },
            },
          },
        }
      : projected;
  if (activeAskKey !== syncedAskKey) {
    setSyncedAskKey(activeAskKey);
    if (decisionOpen) setDecisionOpen(false);
  }
  const heldRequest =
    !completed && readerHolds.some(({ id }) => id === activeWaitingRequest?.id)
      ? activeWaitingRequest?.id
      : undefined;
  // A result review waits on its reader without holding the Done task.
  const resultReview =
    task.state === "done" && !selectedRow ? task.review_request : undefined;
  const reviewRequest =
    reader !== undefined && resultReview?.waits_on?.id === reader
      ? resultReview.id
      : undefined;
  const ready = fileData !== undefined;
  const displayedRequest =
    ready && !focusedRequest && chapter === undefined
      ? projected.scene.ask?.id
      : undefined;
  const inlineRequest =
    displayedRequest === (heldRequest ?? reviewRequest)
      ? (heldRequest ?? reviewRequest)
      : undefined;
  const sponsorQuestion = useTaskSponsorQuestion(
    phone,
    target,
    canAct ? reader : undefined,
    (id) => (id === task.task_id ? task : undefined),
  );
  const sponsorsFailure =
    task.state === "failed" &&
    task.agent_id !== null &&
    isTaskSponsor(task, reader);
  const activeVerdictNotMe =
    writable && verdictNotMe && verdictNotMe.decisionId !== takenBackDecision
      ? verdictNotMe
      : undefined;
  const notMeTarget = activeVerdictNotMe
    ? (task.verdicts.find(({ id }) => id === activeVerdictNotMe.decisionId) ??
      historyRows
        .flatMap((row) => row.verdicts)
        .find(({ id }) => id === activeVerdictNotMe.decisionId))
    : undefined;
  const notMeVersionRow =
    notMeTarget && selectedRow?.version === notMeTarget.version
      ? selectedRow
      : undefined;
  const readsCurrentTaskVerdicts =
    notMeTarget !== undefined &&
    task.state === "done" &&
    notMeTarget.version === task.result_version;
  const notMeStanding = notMeTarget
    ? standingVerdict(
        readsCurrentTaskVerdicts
          ? task.verdicts
          : (notMeVersionRow?.verdicts ?? []),
        notMeTarget.version,
        readsCurrentTaskVerdicts
          ? task.review
          : (notMeVersionRow?.review ?? null),
      )
    : undefined;
  const canCheckNotMeStanding =
    notMeTarget !== undefined &&
    (readsCurrentTaskVerdicts || notMeVersionRow !== undefined);
  if (
    activeVerdictNotMe &&
    canCheckNotMeStanding &&
    checkedDetailsDecisionId !== activeVerdictNotMe.decisionId
  ) {
    setCheckedDetailsDecisionId(activeVerdictNotMe.decisionId);
    if (notMeStanding && notMeStanding.id !== notMeTarget.id) {
      setDetailsDecisionId(activeVerdictNotMe.decisionId);
    }
  }
  const openDetailsForNotMe = Boolean(
    activeVerdictNotMe && detailsDecisionId === activeVerdictNotMe.decisionId,
  );
  useEffect(() => {
    if (!activeVerdictNotMe || !notMeTarget) return;
    if (pinnedForNotMeRef.current === activeVerdictNotMe.decisionId) return;
    pinnedForNotMeRef.current = activeVerdictNotMe.decisionId;
    if (version !== notMeTarget.version) {
      pinVersion(notMeTarget.version);
    }
  }, [activeVerdictNotMe, notMeTarget, version, pinVersion]);

  async function fetchVerdictPreview(target: {
    requestId: string;
    decisionId: string;
  }) {
    const result = await notMeRequestAction({
      namespace: namespaceId,
      space: scene.spaceId,
      request: target.requestId,
      decision: target.decisionId,
      phase: "preview",
      idempotencyKey: newIdempotencyKey(),
    });
    if (!result.ok) {
      setNotMeError({
        messageKey: result.messageKey,
        detail: result.detail,
      });
      if (refreshErrorCodes.has(result.code)) refresh();
      return;
    }
    if (result.value.kind === "preview") {
      setNotMePreview({ items: result.value.items });
    }
  }

  async function requestVerdictPreview() {
    if (!activeVerdictNotMe || notMePending) return;
    setNotMePending(true);
    setNotMeError(undefined);
    setNotMeDialogOutcome(undefined);
    try {
      await fetchVerdictPreview(activeVerdictNotMe);
    } catch {
      setNotMeError({});
    } finally {
      setNotMePending(false);
    }
  }

  async function confirmVerdictNotMe() {
    if (!activeVerdictNotMe || !notMePreview || notMePending) return;
    setNotMePending(true);
    setNotMeDialogOutcome(undefined);
    try {
      const result = await notMeRequestAction({
        namespace: namespaceId,
        space: scene.spaceId,
        request: activeVerdictNotMe.requestId,
        decision: activeVerdictNotMe.decisionId,
        phase: "confirm",
        preview: notMePreview.items,
        idempotencyKey: newIdempotencyKey(),
      });
      if (!result.ok) {
        if (refreshErrorCodes.has(result.code)) {
          setNotMePreview(undefined);
          setNotMeError({
            messageKey: result.messageKey,
            detail: result.detail,
          });
          refresh();
          return;
        }
        setNotMeDialogOutcome({
          kind: "failed",
          messageKey: result.messageKey,
          detail: result.detail,
        });
        return;
      }
      if (result.value.kind === "preview-changed") {
        if (result.value.items) {
          setNotMePreview({ items: result.value.items });
          setNotMeDialogOutcome({ kind: "refused" });
        } else {
          setNotMePreview(undefined);
          await fetchVerdictPreview(activeVerdictNotMe);
        }
        return;
      }
      if (
        result.value.kind === "write" &&
        result.value.value.outcome === "done"
      ) {
        setTakenBackDecision(activeVerdictNotMe.decisionId);
        setNotMePreview(undefined);
        onSelectChoice("current");
        refresh();
      }
    } catch {
      setNotMeDialogOutcome({ kind: "failed" });
    } finally {
      setNotMePending(false);
    }
  }

  const notMeErrorText = notMeError
    ? (refusalText(t, notMeError) ?? notMeMessages.unavailable)
    : undefined;
  const renderedNotMeDialogOutcome: WriteOutcome | undefined =
    notMeDialogOutcome
      ? notMeDialogOutcome.kind === "refused"
        ? { kind: "refused", message: notMeMessages.previewChanged }
        : {
            kind: "failed",
            message:
              refusalText(t, notMeDialogOutcome) ?? notMeMessages.unavailable,
          }
      : undefined;

  return (
    <>
      {notMeErrorText && (
        <Notice tone="danger" role="alert">
          {notMeErrorText}
        </Notice>
      )}
      {(layout === "page" || panelOpen) && (
        <>
          <Opening
            namespace={namespaceId}
            space={scene.spaceId}
            object={{ kind: "task", id: task.task_id }}
            request={
              focusedRequest?.id ??
              (!completed && displayedRequest === activeWaitingRequest?.id
                ? displayedRequest
                : undefined)
            }
          />
          {inlineRequest && (
            <OpenedSignal namespace={namespaceId} request={inlineRequest} />
          )}
          {sponsorsFailure && (
            <OpenedSignal namespace={namespaceId} task={task.task_id} />
          )}
        </>
      )}
      {canAdd && (
        <input
          ref={fileInputRef}
          type="file"
          multiple
          hidden
          onChange={(event) => {
            const picked = event.currentTarget.files
              ? Array.from(event.currentTarget.files)
              : [];
            event.currentTarget.value = "";
            if (picked.length) uploads.add(picked);
          }}
        />
      )}
      {onScreen && sponsorQuestion.dialog}
      <TaskPageView
        resultParts={shownResult ?? undefined}
        {...scene}
        {...shownProjected}
        adding={adding}
        navigation={navigation}
        webBase={webBase}
        taskId={task.task_id}
        taskKey={task.key}
        taskHref={taskHref}
        layout={layout}
        device={phone ? "phone" : "desktop"}
        availability={ready ? "ready" : "loading"}
        spaceBanner={
          onScreen &&
          sponsorQuestion.receipt && (
            <Notice tone="success" role="status">
              {sponsorQuestion.receipt}
            </Notice>
          )
        }
        version={version}
        latestVersion={latestVersion}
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
          if (choiceKey === selectedChoice) return;
          review.clearCheckRecovery();
          review.clearDecidedNow();
          onSelectChoice(choiceKey);
        }}
        versionPage={versionPage}
        resultsPage={resultsPage}
        onVersionChange={(nextVersion) => {
          review.clearCheckRecovery();
          review.clearDecidedNow();
          onVersionChange(nextVersion);
        }}
        tab={tab}
        onTabChange={setTab}
        initialDetails={openDetailsForNotMe}
        onDetailsOpenChange={setDetailsOpen}
        chapter={chapter}
        onChapterChange={setChapter}
        historyPage={historyPage}
        canAct={canAct}
        quietPrompt={sponsorQuestion.prompt(task, shortLink)}
        quietSponsor={sponsorQuestion.action(task)}
        readOnly={Boolean(space.closed)}
        canCancelTask={canCancel}
        offer={{
          ...offer,
          people: offerPeople,
          mode: canAct ? task.offering : undefined,
          link: shortLink,
        }}
        claimOffer={claim}
        offerConnect={
          taker &&
          (offerTaker === "failed" ? (
            <OfferCheckFailed onRetry={refresh} />
          ) : (
            offerConnect
          ))
        }
        canTakeBackVerdict={Boolean(activeVerdictNotMe)}
        takeBackVerdictId={activeVerdictNotMe?.decisionId}
        onTakeBackVerdict={
          activeVerdictNotMe
            ? () => {
                void requestVerdictPreview();
              }
            : undefined
        }
        canRequestReview={false}
        mode={cancel.open ? "cancel" : mode}
        onModeChange={(next) => {
          cancel.setOpen(next === "cancel");
          if (next !== "cancel") setMode(next);
          review.clearError();
          review.clearDecidedNow();
        }}
        pendingVerdict={review.pendingVerdict}
        decisionError={review.decisionError}
        onClearDecisionError={review.clearError}
        verdictConflict={versionConflict}
        decidedNow={review.decidedNow}
        cancelPending={cancel.pending}
        cancelError={cancel.error}
        cancelRefused={cancel.refused}
        onCancel={cancel.onCancel}
        filing={
          (canFile &&
            (filingGoals.length > 0 ||
              task.goal != null ||
              filing.error !== undefined ||
              filing.pending)) ||
          filing.error !== undefined
            ? {
                current: task.goal ?? null,
                options: filingGoals,
                pending: filing.pending,
                error: filing.error,
                readonly: !canFile,
                onSelect: filing.onSelect,
              }
            : undefined
        }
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
        onRetry={refresh}
        stale={Boolean(staleVersion)}
        staleFromVersion={staleVersion?.fromVersion}
        reviewers={[]}
        documents={read?.documents ?? []}
        reading={read?.reading}
        planSheet=""
        previewFile={previewFile}
        onPreviewFileChange={setPreviewFile}
        resultFile={resultFile}
        onResultFileChange={setResultFile}
        decisionOpen={decisionOpen}
        onDecisionOpenChange={(next) => {
          setDecisionOpen(next);
          review.clearError();
          if (next) review.clearDecidedNow();
        }}
        dialog={dialog}
        onDialogChange={(next) => {
          setDialog(next);
          review.clearError();
          if (next !== null) review.clearDecidedNow();
        }}
        onStepUpChange={noop}
        onLatest={() => {
          if (staleVersion && newerResultVersion === undefined) {
            refresh();
            return;
          }
          review.clearCheckRecovery();
          review.clearConflict();
          review.clearDecidedNow();
          selectLatest();
          refresh();
        }}
        onVerdict={review.onVerdict}
        answerRecord={decision.answerRecord}
        answerNote={decision.answerNote}
        lostReplies={decision.lostReplies}
        openRequestIds={
          canAct
            ? [
                ...waitingRequestsForReader(
                  task.waiting_requests,
                  reader,
                ).flatMap(({ id }) => {
                  const req = waitingRequests?.[id];
                  if (!req) return [id];
                  return req.kind === "question" &&
                    req.status === "pending" &&
                    req.decisions.some(
                      ({ operation }) => operation === "answer_request",
                    )
                    ? [req.id]
                    : [];
                }),
                ...(pinnedQuestion ? [pinnedQuestion.detail.id] : []),
              ]
            : []
        }
        requestPager={requestPager}
        onAnswer={decision.onAnswer}
        onApproval={decision.onApproval}
        onUndoAnswer={decision.onUndoAnswer}
        onReview={noop}
        checkRecovery={review.checkRecovery}
        onTest={allowCheck ? review.onTest : undefined}
      />
      <FocusedRequestClient
        key={focusedRequest?.id}
        variant="drawer"
        model={focusedRequest}
        closed={space.closed}
        navigation={navigation}
        phone={phone}
      />
      {activeVerdictNotMe && notMePreview && (
        <TakeBackDialog
          effects={notMePreview.items.filter(
            (item): item is string => typeof item === "string",
          )}
          phone={phone}
          pending={notMePending}
          outcome={renderedNotMeDialogOutcome}
          onConfirm={() => {
            void confirmVerdictNotMe();
          }}
          onClose={() => {
            setNotMePreview(undefined);
            setNotMeDialogOutcome(undefined);
          }}
        />
      )}
    </>
  );
}
