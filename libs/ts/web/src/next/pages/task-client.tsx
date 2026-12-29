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
  TaskVerdictResponse,
  VerdictTaskResult,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { newIdempotencyKey, refusalText } from "../../shell/action-result";
import { notMeRequestAction } from "../actions/request";
import { ConfirmDialogPresence } from "../../shell/confirm-dialog-presence";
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
  const notMeUnavailable = t("web.tasks.taskPage.changeUnavailable", {
    brand: t("brand"),
  });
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
  const [takenBack, setTakenBack] = useState<ReadonlySet<string>>(
    () => new Set(),
  );
  const [lastTakeBack, setLastTakeBack] = useState<{
    base: TaskDetail;
    version: number;
    id: string;
  }>();
  // A take-back receipt cannot say whether a result request reopened.
  const waitingForTakeBack =
    lastTakeBack !== undefined &&
    (first === lastTakeBack.base ||
      (first.state === "done" &&
        first.result_version === lastTakeBack.version &&
        first.verdicts.some(
          ({ id, voided_by }) => id === lastTakeBack.id && !voided_by,
        )));
  const [detailsDecisionId, setDetailsDecisionId] = useState<string>();
  const [checkedDetailsDecisionId, setCheckedDetailsDecisionId] =
    useState<string>();
  const [notMePreview, setNotMePreview] = useState<{
    target: TaskVerdictResponse;
    items: string[];
    key: string;
  }>();
  const [notMePending, setNotMePending] = useState<string>();
  const [notMeError, setNotMeError] = useState<string>();
  const [notMeDialogOutcome, setNotMeDialogOutcome] = useState<WriteOutcome>();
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
    taskForDisplay,
    withdrawnStandingId,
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
    waitingForTakeBack ? undefined : lastTakeBack,
    waitingForTakeBack ? lastTakeBack.version : undefined,
  );
  const refreshWithdrawnVerdict = useEffectEvent(refresh);
  useEffect(() => {
    if (withdrawnStandingId && onScreen) refreshWithdrawnVerdict();
  }, [withdrawnStandingId, onScreen]);
  useReadOnReturn(waitingForTakeBack || Boolean(withdrawnStandingId), refresh);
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
    !completed && readerHolds.length > 1
      ? {
          position: activeHoldIndex + 1,
          total: readerHolds.length,
          onPrevious: () => {
            const previous =
              readerHolds[
                (activeHoldIndex + readerHolds.length - 1) % readerHolds.length
              ];
            if (previous) {
              setSelectedRequestId(previous.id);
              setSyncedAskKey(previous.id);
            }
          },
          onNext: () => {
            const next =
              readerHolds[(activeHoldIndex + 1) % readerHolds.length];
            if (next) {
              setSelectedRequestId(next.id);
              setSyncedAskKey(next.id);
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
  const projected = projectTask(taskForDisplay, {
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
  const verdicts = new Map(
    [
      ...historyRows.flatMap((row) => row.verdicts),
      ...taskForDisplay.verdicts,
    ].map((verdict) => [verdict.id, verdict]),
  );
  const targets =
    canAct && reader !== undefined && !waitingForTakeBack
      ? [...verdicts.values()].filter(
          ({ id, not_me, voided_by }) =>
            !voided_by &&
            !takenBack.has(id) &&
            not_me?.state === "available" &&
            not_me.decision === id &&
            (not_me.operation === "not_me_request" ||
              not_me.task.task_id === task.task_id),
        )
      : [];
  const activeVerdictNotMe =
    verdictNotMe && !takenBack.has(verdictNotMe.decisionId)
      ? verdictNotMe
      : undefined;
  const notMeTarget =
    activeVerdictNotMe && verdicts.get(activeVerdictNotMe.decisionId);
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
          ? taskForDisplay.verdicts
          : (notMeVersionRow?.verdicts ?? []),
        notMeTarget.version,
        readsCurrentTaskVerdicts
          ? taskForDisplay.review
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
    if (notMeStanding?.id !== notMeTarget.id) {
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

  async function takeBackVerdict(id: string, confirm = false) {
    const preview = confirm ? notMePreview : undefined;
    const picked =
      preview?.target ?? targets.find((verdict) => verdict.id === id);
    const selector = picked?.not_me;
    if (
      !picked ||
      !selector ||
      notMePending ||
      (confirm && !preview) ||
      (!confirm && notMePreview)
    )
      return;
    setNotMePending(id);
    setNotMeError(undefined);
    setNotMeDialogOutcome(undefined);
    const act = (seen?: typeof preview) =>
      notMeRequestAction({
        namespace: namespaceId,
        space: scene.spaceId,
        ...(selector.operation === "not_me_request"
          ? { request: selector.request.id }
          : { task: selector.task.task_id }),
        decision: picked.id,
        phase: seen ? "confirm" : "preview",
        preview: seen?.items,
        idempotencyKey: seen?.key ?? newIdempotencyKey(),
      });
    let changed = false;
    try {
      let result = await act(preview);
      changed = result.ok && result.value.kind === "preview-changed";
      if (
        result.ok &&
        result.value.kind === "preview-changed" &&
        !result.value.items
      ) {
        setNotMePreview(undefined);
        result = await act();
      }
      if (
        result.ok &&
        result.value.kind === "write" &&
        result.value.value.outcome === "done"
      ) {
        setTakenBack((prior) => new Set(prior).add(id));
        setLastTakeBack({ base: first, version: picked.version, id });
        setVerdictOverride(undefined);
        review.clearTakenBackConflict(picked.version);
        setNotMePreview(undefined);
        refresh();
        return;
      }
      const items =
        result.ok && result.value.kind !== "write" && result.value.items;
      if (items) {
        setNotMePreview({ target: picked, items, key: newIdempotencyKey() });
        if (changed)
          setNotMeDialogOutcome({
            kind: "refused",
            message: notMeMessages.previewChanged,
          });
        return;
      }
      const message =
        (!result.ok && refusalText(t, result)) || notMeUnavailable;
      const refusal =
        !result.ok &&
        (refreshErrorCodes.has(result.code) ||
          [
            "space.archived",
            "space.held",
            "request.relay_not_allowed",
          ].includes(result.code));
      if (preview && !changed && !refusal)
        setNotMeDialogOutcome({ kind: "failed", message });
      else {
        setNotMePreview(undefined);
        setNotMeError(message);
        if (refusal) refresh();
      }
    } catch {
      if (preview && !changed)
        setNotMeDialogOutcome({
          kind: "failed",
          message: notMeUnavailable,
        });
      else setNotMeError(notMeUnavailable);
    } finally {
      setNotMePending(undefined);
    }
  }

  return (
    <>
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
        {...projected}
        adding={adding}
        navigation={navigation}
        webBase={webBase}
        taskId={task.task_id}
        taskKey={task.key}
        taskHref={taskHref}
        layout={layout}
        device={phone ? "phone" : "desktop"}
        availability={
          ready && !(waitingForTakeBack && version === lastTakeBack.version)
            ? "ready"
            : "loading"
        }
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
        takeBackVerdictIds={targets.map(({ id }) => id)}
        focusVerdictId={activeVerdictNotMe?.decisionId}
        pendingTakeBackVerdictId={notMePending}
        notMeError={notMeError}
        onTakeBackVerdict={(id) => {
          void takeBackVerdict(id);
        }}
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
            ? waitingRequestsForReader(task.waiting_requests, reader).flatMap(
                ({ id }) => {
                  const req = waitingRequests?.[id];
                  if (!req) return [id];
                  return req.kind === "question" &&
                    req.status === "pending" &&
                    req.decisions.some(
                      ({ operation }) => operation === "answer_request",
                    )
                    ? [req.id]
                    : [];
                },
              )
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
      <ConfirmDialogPresence
        selection={notMePreview}
        presentation={phone ? "sheet" : "dialog"}
      >
        {(preview, presence) => (
          <TakeBackDialog
            {...presence}
            effects={preview.items}
            phone={phone}
            pending={notMePending !== undefined}
            outcome={notMeDialogOutcome}
            onConfirm={() => {
              void takeBackVerdict(preview.target.id, true);
            }}
            onClose={() => {
              setNotMePreview(undefined);
            }}
          />
        )}
      </ConfirmDialogPresence>
    </>
  );
}
