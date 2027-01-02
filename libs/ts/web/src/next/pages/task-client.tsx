"use client";

import { Notice } from "@lorebay/ui/notice";
import { formats } from "@lorebay/ui/format";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import { agentName } from "../../agent-name";
import { useLocale, useTranslations } from "#translator";
import { useRouter, useSearchParams } from "next/navigation";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type ComponentProps,
  type ReactNode,
} from "react";

import type {
  TaskDetail,
  TaskRequestDetail,
  TaskVerdictResponse,
  VerdictTaskResult,
} from "../../api/tasks";
import { isReleased } from "../../capabilities";
import {
  isBrowserOffline,
  newIdempotencyKey,
  refusalText,
} from "../../shell/action-result";
import { FrameOfflineRetry } from "../../shell/offline-retry";
import { notMeRequestAction } from "../actions/request";
import { ConfirmDialogPresence } from "../../shell/confirm-dialog-presence";
import { markTaskOpenedAction } from "../actions/task";
import {
  TakeBackDialog,
  useNotMeMessages,
} from "../../views/spaces/requests/take-back-dialog";
import { refreshErrorCodes } from "./request-decision";
import { resolveTaskVerdicts } from "./task-verdicts";
import { useTaskSponsorQuestion } from "./task-sponsor-question";
import { OpenedSignal, Opening } from "../../shell/opening";
import { RecentVisit } from "../../shell/recent-visits";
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
import { StaleResultNotice } from "../../views/spaces/tasks/task-page/task-header";
import type {
  Mode,
  TaskGoalOption,
  Verdict,
} from "../../views/spaces/tasks/task-page/use-task";
import { useSpacePanelKept } from "../layouts/space-panel";
import {
  fileContentUrl,
  isSameSpacePanelHref,
  spaceFileHref,
} from "./files-data";
import { FocusedRequestClient } from "./focused-request-client";
import type { FocusedRequestModel } from "./request-projection";
import {
  TaskProposalErase,
  type TaskProposalErasure,
} from "./task-proposal-erase";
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
  resultChoices,
  useResultVersions,
  useTaskCancel,
  useTaskDecision,
  useTaskFiling,
  useTaskOutline,
} from "./task-session";
import { projectReading } from "./task-reading";
import { waitingRequestsForReader } from "./task-request";
import { fileNameKind } from "../../views/spaces/tasks/task-page/files-model";
import { buildTilePreview } from "./tile-preview-view";
import { useTaskFiles } from "./task-texts";
import { reversalOutcomeId, useDecisionOutcomes } from "./request-held";
import { useTaskReview, type ScopedVerdictState } from "./use-task-review";
import { listedUpload, useTaskUploads } from "./use-task-uploads";
import { usePhone } from "./use-phone";
import { useRecordComments } from "./use-record-comments";
import { useReadOnReturn } from "./use-read-on-return";
import { taskOfferFact } from "./task-offer";
import { useTaskOffer } from "./task-offer-client";
import type { OfferPerson, OfferTaker } from "./task-offer-data";
import {
  OfferCheckFailed,
  claimOfferAction,
} from "../../views/spaces/tasks/task-page/offer-claim";

const noop = () => {};
const initiallyOnline = () => false;

function watchConnection(update: () => void) {
  window.addEventListener("online", update);
  window.addEventListener("offline", update);
  return () => {
    window.removeEventListener("online", update);
    window.removeEventListener("offline", update);
  };
}

/** The task after a cancel, until the page's own read is as new. */
function newestTask(first: TaskDetail, answered: TaskDetail | undefined) {
  return answered &&
    Date.parse(answered.state_changed_at) > Date.parse(first.state_changed_at)
    ? { ...answered, outline: first.outline }
    : first;
}

export function TaskClient({
  namespaceId,
  accountId,
  scene,
  webBase,
  reader,
  space,
  first,
  waitingRequest,
  waitingRequests,
  reviewRequest: readReviewRequest,
  staleResult,
  focusedRequest,
  proposalErasure,
  verdictNotMe,
  filingGoals = [],
  offerPeople,
  offerTaker,
  offerConnect,
  clock,
}: {
  namespaceId: string;
  accountId?: string;
  scene: SceneNavigation;
  webBase: string;
  reader: string | undefined;
  space: TaskSpaceAccess;
  first: TaskDetail;
  waitingRequest?: TaskRequestDetail;
  waitingRequests?: Readonly<Record<string, TaskRequestDetail>>;
  reviewRequest?: TaskRequestDetail;
  staleResult?: ComponentProps<typeof StaleResultNotice>;
  focusedRequest?: FocusedRequestModel;
  proposalErasure?: TaskProposalErasure;
  verdictNotMe?: { requestId: string; decisionId: string };
  filingGoals?: readonly TaskGoalOption[];
  offerPeople?: readonly OfferPerson[];
  offerTaker?: OfferTaker["kind"];
  offerConnect?: ReactNode;
  clock: TaskClock;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const notMeMessages = useNotMeMessages();
  const decisionOutcomes = useDecisionOutcomes(namespaceId);
  const notMeUnavailable = t("web.tasks.taskPage.changeUnavailable", {
    brand: t("brand"),
  });
  const router = useRouter();
  const search = useSearchParams();
  const refresh = useAppRefresh();
  const { panelOpen } = useSpacePanelKept();
  const phone = usePhone();
  const [answered, setAnswered] = useState<TaskDetail>();
  const [goalOverride, setGoalOverride] = useState<{
    base: TaskDetail;
    goal: TaskGoalOption | null;
  }>();
  const [selectedRequestId, setSelectedRequestId] = useState<string>();
  const [savedVerdict, setSavedVerdict] = useState<VerdictTaskResult>();
  const [verdictState, setVerdictState] = useState<ScopedVerdictState>();
  const [withdrawalMarks, setWithdrawalMarks] =
    useState<ReadonlyMap<string, TaskVerdictResponse>>();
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
  const [takenBack, setTakenBack] = useState<
    ReadonlyMap<string, { id: string; version: number }>
  >(() => new Map());
  const lastTakeBack = [...takenBack.values()].at(-1);
  const [detailsDecision, setDetailsDecision] = useState<{
    id: string;
    earlier: boolean;
  }>();
  const [notMePreview, setNotMePreview] = useState<{
    id: string;
    items: string[];
  }>();
  const [notMePending, setNotMePending] = useState<string>();
  const [notMeError, setNotMeError] = useState<string>();
  const [notMeDialogOutcome, setNotMeDialogOutcome] = useState<WriteOutcome>();
  const baseTask = useMemo(
    () => newestTask(first, answered),
    [first, answered],
  );
  const task = useMemo(
    () =>
      goalOverride?.base === first
        ? { ...baseTask, goal: goalOverride.goal }
        : baseTask,
    [baseTask, first, goalOverride],
  );
  const finished = task.state === "done";
  const commentsEnabled =
    isReleased("comments", scene.navigation.released) &&
    Boolean(reader) &&
    task.result_version > 0;
  const savedResultComment =
    commentsEnabled && !finished && task.state !== "canceled"
      ? search.get("comment")
      : null;
  // Opening a finished task reads its results, which New for you and the Tasks list go by.
  // A result can reach the Inbox after the page opened; its hint rereads `first`.
  useEffect(() => {
    if (!finished) return;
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
  }, [finished, first, namespaceId, refresh, task.task_id]);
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
    selectedRow,
    historyRows,
    cachedRows,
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
    lastTakeBack,
  );
  const revealCommentResult = useEffectEvent(() => {
    if (version === 0) pinVersion(task.result_version);
  });
  useEffect(() => {
    if (savedResultComment) revealCommentResult();
  }, [savedResultComment, task.task_id]);
  const permissions = scene.navigation.permissions;
  const writable =
    !space.closed && (permissions?.has("write_content") ?? false);
  const canAct = writable && canActInSpace(space);
  const verdicts = resolveTaskVerdicts(task, {
    version,
    history: historyRows,
    cached: cachedRows,
    remembered: withdrawalMarks,
    saved: savedVerdict,
    takenBack,
    conflict:
      verdictState?.taskId === task.task_id ? verdictState.conflict : undefined,
    takeBackReader: canAct ? reader : undefined,
  });
  if (verdicts.marks.size > (withdrawalMarks?.size ?? 0))
    setWithdrawalMarks(verdicts.marks);
  if (verdicts.readSaved) setSavedVerdict(undefined);
  if (verdicts.dismissedConflict) setVerdictState(undefined);

  const refreshWithdrawnVerdict = useEffectEvent(refresh);
  const { refreshFor } = verdicts;
  useEffect(() => {
    if (refreshFor) refreshWithdrawnVerdict();
  }, [refreshFor]);
  useReadOnReturn(
    Boolean(
      refreshFor || (lastTakeBack && !verdicts.marks.has(lastTakeBack.id)),
    ),
    refresh,
  );
  const completed = selectedRow !== undefined || task.state === "done";
  const fileVersion = version > 0 ? version : undefined;
  const fileData = useTaskFiles(source, fileVersion, task);
  const manifestFailed = completed && fileData === null;
  const failedDocuments = useMemo(
    () =>
      manifestFailed
        ? [
            {
              id: `manifest:${String(fileVersion ?? 0)}`,
              key: task.key,
              name: task.title,
              version: fileVersion ?? 0,
            },
          ]
        : (fileData?.failedFiles ?? []),
    [manifestFailed, fileVersion, task.key, task.title, fileData?.failedFiles],
  );
  const shownResult = result && {
    ...result,
    deliverables: fileData?.result?.deliverables ?? [],
    open:
      fileData?.result?.open ?? result.open.filter(({ passage }) => !passage),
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
  const fileInputRef = useRef<HTMLInputElement>(null);
  const canAdd =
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
  );
  const taskHref = sceneRouteHref(webBase, scene, "task", task.key);
  const fullTaskHref = taskHref
    ? (URL.parse(taskHref, webBase)?.href ?? taskHref)
    : undefined;
  const navigation = scene.navigation;
  const frameOffline = useContext(FrameOfflineRetry) !== null;
  const browserOffline = useSyncExternalStore(
    watchConnection,
    isBrowserOffline,
    initiallyOnline,
  );
  const resultComments = useRecordComments({
    enabled: commentsEnabled,
    load: finished || task.state === "canceled" || version > 0,
    webBase,
    namespaceId,
    spaceId: scene.spaceId,
    space,
    viewerId: reader ?? "",
    recordKind: "result",
    recordRef: task.task_id,
    recordId: task.task_id,
    recordLabel: t("web.tasks.taskPage.commentRecordLabel", {
      title: `\u2068${task.title}\u2069`,
    }),
    recordHref: fullTaskHref ?? "",
    currentVersion: version > 0 ? version : undefined,
    readAt: clock.now,
    timeZone: clock.timeZone,
    offline: frameOffline || browserOffline,
    canWriteContent: permissions?.has("write_content") === true,
  });
  const downloadUrl = (fileId: string, version?: number) => {
    return version === undefined
      ? undefined
      : { url: fileContentUrl(source, fileId, version).href };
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
  useReadOnReturn(taker && offerTaker === "connect", refresh);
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
    verdicts,
    files: completed || version === 0 ? (fileData?.files ?? []) : [],
    waitingRequest: activeWaitingRequest,
    reviewRequest: readReviewRequest,
    offerFact: taskOfferFact(t, task, clock, offerHref),
    taskHref: fullTaskHref,
    taskShortLink: shortLink,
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
    fileThumbnail: () => undefined,
    fileThumbnailPreview: (file) => {
      const previewsReleased = fileData?.previewsReleased ?? false;
      const entry = file.version_id
        ? fileData?.tilePreviews[file.version_id]
        : undefined;
      return buildTilePreview({
        entry,
        previewsReleased,
        kind: file.kind,
        name: file.name,
        size: file.size !== undefined ? formats(locale).size(file.size) : "",
        webBase,
        namespaceId,
        renderedPx: 88,
        sizes: "88px",
        legacyCover: {
          kind: fileNameKind(file.name),
        },
      });
    },
    downloadUrl,
    placedNotes: read?.placed,
    documents: read?.documents,
    hiddenRuns: fileData?.hiddenRuns,
    unavailableHidden: fileData?.unavailableHidden,
  });
  const visibleFileIds = new Set(projected.files.map(({ id }) => id));
  const retireUploads = uploads.retire;
  useEffect(() => {
    if (!fileData?.files.length) return;
    retireUploads(fileData.files);
  }, [fileData, retireUploads, uploads.rows]);
  const uploadRows = uploads.rows.filter(
    (row) => !listedUpload(row, visibleFileIds),
  );
  const adding =
    isCurrentVersion &&
    (canAdd || uploadRows.length > 0 || uploads.justAddedIds.size > 0)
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
          justAddedIds: uploads.justAddedIds,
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
      withdrawn: verdicts.withdrawn,
      verdictState,
      setVerdictState,
      onVerified: applyVerifiedItem,
      onVerdictApplied: (applied) => {
        setSavedVerdict(applied);
      },
      onVersionChanged: (fromVersion, direct) => {
        if (direct) selectLatest();
        else if (fromVersion > 0) pinVersion(fromVersion);
      },
      onRefresh: refresh,
    },
  );
  const versionConflict = verdicts.conflict;
  const staleVersion =
    versionConflict?.kind === "version_changed" &&
    versionConflict.fromVersion === version
      ? versionConflict
      : undefined;
  const newerResultVersion =
    task.result_version > version ? task.result_version : undefined;
  const latestVersion = staleVersion
    ? newerResultVersion
    : task.result_version || undefined;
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
    task.state === "done" && !selectedRow
      ? verdicts.task.review_request
      : undefined;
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
  const { targets } = verdicts;
  const previewAvailable =
    notMePreview && targets.some(({ id }) => id === notMePreview.id);
  if (notMePreview && !previewAvailable) setNotMePreview(undefined);
  const notMeTarget = targets.find(({ id }) => id === verdictNotMe?.decisionId);
  if (notMeTarget && detailsDecision?.id !== notMeTarget.id) {
    setDetailsDecision({
      id: notMeTarget.id,
      earlier:
        verdicts.versions.get(notMeTarget.version)?.standing?.id !==
        notMeTarget.id,
    });
  }
  useEffect(() => {
    if (!notMeTarget || pinnedForNotMeRef.current === notMeTarget.id) return;
    pinnedForNotMeRef.current = notMeTarget.id;
    if (version !== notMeTarget.version) pinVersion(notMeTarget.version);
  }, [notMeTarget, version, pinVersion]);

  async function takeBackVerdict(id: string, confirm = false) {
    const preview = confirm ? notMePreview : undefined;
    const picked = targets.find(
      (verdict) => verdict.id === (preview?.id ?? id),
    );
    const selector = picked?.not_me;
    const decisionId =
      selector?.operation === "not_me_request"
        ? selector.request.id
        : `not-me:${task.task_id}`;
    if (
      !picked ||
      !selector ||
      notMePending ||
      decisionOutcomes.locked(decisionId) ||
      (confirm && !preview) ||
      (!confirm && notMePreview)
    )
      return;
    setNotMePending(id);
    setNotMeError(undefined);
    setNotMeDialogOutcome(undefined);
    const key = newIdempotencyKey();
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
        idempotencyKey: key,
      });
    let changed = false;
    try {
      let result = preview
        ? await decisionOutcomes.run(
            decisionId,
            key,
            () => act(preview),
            reversalOutcomeId(selector),
          )
        : await act();
      if (!result || result === "accepted") {
        if (result === "accepted") {
          setTakenBack((prior) =>
            new Map(prior).set(id, { id, version: picked.version }),
          );
          setNotMePreview(undefined);
        }
        refresh();
        return;
      }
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
        setTakenBack((prior) =>
          new Map(prior).set(id, { id, version: picked.version }),
        );
        setNotMePreview(undefined);
        refresh();
        return;
      }
      const items =
        result.ok && result.value.kind !== "write" && result.value.items;
      if (items) {
        setNotMePreview({ id, items });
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
      {!focusedRequest?.id && (
        <RecentVisit kind="task" id={task.task_id} spaceId={scene.spaceId} />
      )}
      {inlineRequest && (
        <OpenedSignal namespace={namespaceId} request={inlineRequest} />
      )}
      {sponsorsFailure && (
        <OpenedSignal namespace={namespaceId} task={task.task_id} />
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
      {sponsorQuestion.dialog}
      <TaskPageView
        resultParts={shownResult ?? undefined}
        viewerId={reader}
        {...scene}
        {...projected}
        resultComments={resultComments}
        adding={adding}
        navigation={navigation}
        webBase={webBase}
        taskId={task.task_id}
        taskKey={task.key}
        taskHref={taskHref}
        layout="page"
        device={phone ? "phone" : "desktop"}
        availability={ready ? "ready" : "loading"}
        spaceBanner={
          <>
            {staleResult && <StaleResultNotice {...staleResult} />}
            {sponsorQuestion.receipt && (
              <Notice tone="success" role="status">
                {sponsorQuestion.receipt}
              </Notice>
            )}
          </>
        }
        version={version}
        latestVersion={latestVersion}
        resultChoices={resultChoices(
          t,
          locale,
          task,
          historyRows,
          clock.timeZone,
          verdicts,
        )}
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
        initialDetails={Boolean(
          phone && detailsDecision && detailsDecision.id === notMeTarget?.id,
        )}
        onDetailsOpenChange={setDetailsOpen}
        chapter={chapter}
        onChapterChange={setChapter}
        historyPage={historyPage}
        canAct={canAct}
        quietPrompt={sponsorQuestion.prompt(task, shortLink)}
        quietSponsor={sponsorQuestion.action(task, {
          variant: phone ? "primary" : "ghost",
        })}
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
        focusVerdictId={notMeTarget?.id}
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
        verdictStatus={review.verdictStatus}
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
          if (panelOpen && isSameSpacePanelHref(webBase, scene, href)) {
            router.replace(href, { scroll: false });
          } else {
            router.push(href);
          }
        }}
        onRetry={refresh}
        stale={Boolean(staleVersion)}
        staleFromVersion={staleVersion?.fromVersion}
        failedDocuments={failedDocuments}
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
        openDeclineIds={
          canAct
            ? waitingRequestsForReader(task.waiting_requests, reader).flatMap(
                ({ id }) => {
                  const req = waitingRequests?.[id];
                  if (!req) return [id];
                  return req.kind === "approval" &&
                    req.status === "pending" &&
                    req.decisions.some(
                      ({ operation }) => operation === "decline_request",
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
        erasableProposals={
          proposalErasure &&
          Object.fromEntries(
            Object.keys(proposalErasure.names).map((id) => [
              id,
              {
                label: proposalErasure.labels[id],
                render: (onErased: () => void) => (
                  <TaskProposalErase
                    key={id}
                    scope={proposalErasure}
                    proposal={id}
                    phone={phone}
                    onErased={onErased}
                  />
                ),
              },
            ]),
          )
        }
        closed={space.closed}
        navigation={navigation}
        phone={phone}
      />
      <ConfirmDialogPresence
        selection={previewAvailable ? notMePreview : undefined}
        presentation={phone ? "sheet" : "dialog"}
      >
        {(preview, presence) => {
          const selector = targets.find(({ id }) => id === preview.id)?.not_me;
          const decisionId =
            selector?.operation === "not_me_request"
              ? selector.request.id
              : `not-me:${task.task_id}`;
          return (
            <TakeBackDialog
              {...presence}
              effects={preview.items}
              phone={phone}
              pending={
                notMePending !== undefined ||
                decisionOutcomes.locked(decisionId)
              }
              outcome={
                decisionOutcomes.outcome(
                  selector ? reversalOutcomeId(selector) : undefined,
                ) ?? notMeDialogOutcome
              }
              onConfirm={() => {
                void takeBackVerdict(preview.id, true);
              }}
              onClose={() => {
                setNotMePreview(undefined);
              }}
            />
          );
        }}
      </ConfirmDialogPresence>
    </>
  );
}
