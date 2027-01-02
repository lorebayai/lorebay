"use client";

import { personFirstName } from "@lorebay/ui/person-initials";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import {
  allowedRouteHref,
  routeIsVisible,
  viewStateKey,
} from "../../../../shell/route-navigation";
import { FrameWebBase } from "../../../../shell/app-frame";

import {
  scrollResultComments,
  type RecordComments,
} from "../../comments/comments-panel";
import type { ResultVerdict as Verdict } from "../../requests/waiting-on-you/result-verdict";
import type {
  Doc,
  FileComment,
  ReadingMode,
  ReviewReading,
} from "@lorebay/ui/result-reader";
import {
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { unreadResultPart } from "./result-read";
import { useDraftMoveHold } from "../../../../shell/hold-move";
import {
  useForgetKeptDraft,
  useForgetOnLeave,
  useKeptEntries,
} from "../../../../shell/kept-draft";
import type { TaskFileAdding } from "./add-file";
import type { FileRecord } from "./files-model";
import type {
  HistoryChapter,
  HistoryPage,
  HistoryRequest,
} from "./history/history";
import type { Ask, RequestPager, Scene, TaskActor, Tested } from "./model";
import type { TaskRecord } from "./task-record";
import type { OfferControls } from "./offer-dialog";
import type { WaitingAction } from "@lorebay/ui/waiting-card";
import type { WriteOutcome } from "@lorebay/ui/outcome-line";
import type { ReasonFieldValue } from "@lorebay/ui/reason-field";
import type { SceneNavigation } from "../../../../shell/route-navigation";
import { isReleased } from "../../../../capabilities";
import { requiresInboxHandoff } from "../../../../api/requests";
import type { StepUpDecision } from "../../requests/step-up/model";
import type {
  DecisionCapture,
  StepUpViewProps,
} from "../../requests/step-up/step-up-view";
import type { DecisionDetails } from "../../requests/request";
import {
  isAskForReader,
  isUnrequestedDelivery,
  questionBindingKey,
  matchesLiveTaskResult,
  taskDeclineDetails,
  taskResultFor,
  type BoundTaskResult,
  type LiveTaskResultBinding,
  type QuestionBinding,
} from "./model";
import type {
  CanceledContent,
  DeliveredContent,
  FailedContent,
  NowContent,
  PlannedContent,
  TaskReference,
} from "./views";

export type { ResultVerdict as Verdict } from "../../requests/waiting-on-you/result-verdict";
/** The sections of a task that has no result yet. */
export type TabId = "result" | "files" | "details";
export type Mode = "ask" | "changes" | "decline" | "cancel" | "reviewers";
export type SponsorQuestionTopic = "stop" | "quiet" | "retry" | "suggestion";
export type SponsorQuestion = {
  topic: SponsorQuestionTopic;
  words: string;
  status?: string;
};

type Availability =
  "ready" | "loading" | "not-found" | "no-access" | "offline" | "read-only";

export type TaskApproval =
  | { operation: "approve_request"; version: number }
  | { operation: "decline_request"; version: number; reason?: string };

export type TaskAnswer = { optionId: string; hold: true } | { text: string };
export type TaskRequestOutcome =
  | { ok: true }
  | {
      ok: false;
      error: string;
      code?: string;
      outcomeKind?: "refused" | "pending";
      latest?: boolean;
      conflict?: "already_decided" | "version_changed";
    };
type TaskRequestAction<Args extends unknown[]> =
  | ((...args: Args) => void)
  | ((...args: Args) => TaskRequestOutcome | Promise<TaskRequestOutcome>);

function isFailedRequestOutcome(
  outcome: unknown,
): outcome is Extract<TaskRequestOutcome, { ok: false }> {
  return (
    typeof outcome === "object" &&
    outcome !== null &&
    "ok" in outcome &&
    outcome.ok === false &&
    "error" in outcome &&
    typeof outcome.error === "string"
  );
}

export function useQuestionAcceptance(readerId?: string) {
  const actions = useRef(new Map<string, "answered" | "undone">());
  function guard<Result>(
    subject: QuestionBinding,
    mark: "answered" | "undone",
    run: () => Result,
  ) {
    const key = viewStateKey(readerId, questionBindingKey(subject));
    if (actions.current.get(key) === mark) return;
    actions.current.set(key, mark);
    try {
      const result = run();
      if (
        result &&
        typeof result === "object" &&
        "then" in result &&
        typeof (result as PromiseLike<unknown>).then === "function"
      ) {
        return Promise.resolve(result).catch((error: unknown) => {
          if (actions.current.get(key) === mark) actions.current.delete(key);
          throw error;
        }) as Result;
      }
      return result;
    } catch (error) {
      if (actions.current.get(key) === mark) actions.current.delete(key);
      throw error;
    }
  }
  return {
    answer<Result>(subject: QuestionBinding, run: () => Result) {
      return guard(subject, "answered", run);
    },
    undo<Result>(subject: QuestionBinding, run: () => Result) {
      return guard(subject, "undone", run);
    },
  };
}

export interface AnswerRecord {
  id: string;
  taskId: string;
  spaceId: string;
  requestVersion?: number;
  holdId?: string;
  optionId?: string;
  words: string;
  reason?: string;
  date: string;
  due?: number;
  channel: string;
}

export interface EarlierVerdict {
  id?: string;
  sequence?: number;
  review?: "unreviewed" | "changes_requested" | "accepted" | "declined";
  who: string;
  version: number;
  when: string;
  at?: string;
  words: string;
  channel: string;
  relayQuote?: string;
  relayBy?: string;
  relayAttribution?: string;
  voidedBy?: { id: string; name: string };
  ownParty?: boolean;
  reason?: string;
  tag?: string;
  declineCode?: "duplicate" | "not_needed" | "wrong_approach";
  declineReason?: string;
  declineOfKey?: string;
}

export interface ResultChoice {
  key: string;
  label: string;
  version: number;
  attempt: number;
  kind: "current" | "saved";
  review?: string;
  date?: string;
}

export type VoidedVerdict = EarlierVerdict & { mark: string };

export interface ReviewDraft {
  /** Names the review these choices were made on; another review starts blank. */
  key: string;
  picked: Verdict | null;
  changes: ReasonFieldValue;
  decline: ReasonFieldValue;
  duplicateKey: string;
}

interface ReadingRequest {
  id: string;
  token: number;
  place?: string;
}

export interface TaskGoalOption {
  id: string;
  key: string;
  title: string;
}

export interface TaskFiling {
  current: TaskGoalOption | null;
  options: readonly TaskGoalOption[];
  pending: boolean;
  error?: string;
  readonly?: boolean;
  onSelect: (goal: string) => void;
}

export interface TaskPageViewProps extends SceneNavigation {
  taskId: string;
  taskKey: string;
  result?: BoundTaskResult;
  /** The selected result version, for a sheet that covers it. */
  resultParts?: {
    headline?: string | null;
    deliverables: readonly { role?: string }[];
    decisions: readonly unknown[];
  };
  liveResult?: LiveTaskResultBinding;
  duplicateTaskKeys?: ReadonlySet<string>;
  layout: "page" | "panel" | "sheet";
  viewerId?: string;
  embedded?: "list" | "board";
  returnedPrompt?: { label: string; text: string };
  deliverable?: {
    title: string;
    summary: string;
    href?: string;
    cover?: boolean;
  };
  scene: Scene;
  device: "desktop" | "phone";
  version: number;
  latestVersion?: number;
  long?: boolean;
  availability: Availability;
  unavailableReason?: string;
  canAccept: boolean;
  nameVerdictVersion?: boolean;
  canDecideResult?: boolean;
  canRequestReview?: boolean;
  canAct?: boolean;
  readOnly?: boolean;
  canCancelTask?: boolean;
  offer?: OfferControls;
  claimOffer?: WaitingAction;
  offerConnect?: ReactNode;
  isSponsor?: boolean;
  hearsNextChat?: boolean;
  ownAgentWork?: boolean;
  canAnswer?: boolean;
  takeBackVerdictIds?: readonly string[];
  focusVerdictId?: string;
  pendingTakeBackVerdictId?: string;
  notMeError?: string;
  waitingOnReviewer?: string;
  pendingVerdict?: boolean;
  decisionError?: string;
  onClearDecisionError?: () => void;
  verdictConflict?: {
    kind: "already_decided" | "version_changed";
    message: string;
    fromVersion?: number;
    direct?: boolean;
  };
  failedDocuments?: readonly {
    id: string;
    key: string;
    name: string;
    version: number;
    status?: number;
  }[];
  stale: boolean;
  staleFromVersion?: number;
  taskHref?: string;
  shortLink?: string;
  planSheetHref?: string;
  backHref?: string;
  onBack?: () => void;
  actors?: Readonly<Record<string, TaskActor>>;
  spaceBanner?: ReactNode;
  stepUp?: boolean;
  approvalStepUp?: StepUpViewProps;
  onStepUpChange: (open: boolean) => void;
  onCloseFocus?: () => void;
  historyLocations?: Readonly<Record<string, number>>;
  acceptanceAuthority?: string;
  fileComments?: readonly FileComment[];
  resultComments?: RecordComments;
  resultVersions?: readonly number[];
  resultChoices?: readonly ResultChoice[];
  selectedChoice?: string;
  onSelectChoice?: (key: string) => void;
  versionPage?: {
    /** The version being read. */
    loading?: number;
    unavailable?: boolean;
    error?: string;
    onRetry: () => void;
  };
  resultsPage?: {
    hasMore: boolean;
    loading: boolean;
    error?: string;
    onMore: () => void;
    onRetry: () => void;
  };
  reading?: ReviewReading;
  confidence?: { level: string; words: string };
  returnReason?: string;
  returnTag?: string;
  earlierVerdicts: readonly EarlierVerdict[];
  takenBackDecisions?: readonly { id: string; words: string }[];
  mode?: Mode;
  onModeChange?: (mode: Mode) => void;
  tab: TabId;
  onTabChange: (tab: TabId) => void;
  previewFile?: string | null;
  onPreviewFileChange: (file: string | null) => void;
  resultFile?: string;
  onResultFileChange: (file: string) => void;
  onVersionChange: (version: number) => void;
  chapter?: number;
  onChapterChange: (chapter: number | undefined) => void;
  /** Set when `content.history` holds only the checkpoints read so far. */
  historyPage?: HistoryPage;
  decisionOpen?: boolean;
  onDecisionOpenChange: (open: boolean) => void;
  dialog?: Verdict | null;
  onDialogChange: (dialog: Verdict | null) => void;
  initialCheck?: string;
  initialTestedRow?: string;
  checkRecovery?: {
    item: string;
    version: number;
    message: string;
  };
  /** Opens with the details drawer showing. */
  initialDetails?: boolean;
  /** Called when the details drawer opens or closes. */
  onDetailsOpenChange?: (open: boolean) => void;
  /** Opens with the Tested items showing. */
  initialTested?: boolean;
  verdict?: Verdict | null;
  verdictReason?: string;
  decidedNow?: boolean;
  reviewer?: string | null;
  cancelReason?: string;
  cancelPending?: boolean;
  /** Why the last cancel was refused. */
  cancelError?: string;
  /** Set once the server says the task can't be canceled. */
  cancelRefused?: boolean;
  filing?: TaskFiling;
  sponsorQuestions?: readonly SponsorQuestion[];
  answerRecord?: AnswerRecord | null;
  /** Why the answer or its Undo is cut off; "unknown" holds the options back. */
  answerNote?: WriteOutcome;
  verdictStatus?: WriteOutcome;
  /** Requests where a reply was lost: their written words may be recorded. */
  lostReplies?: ReadonlySet<string>;
  undoable?: boolean;
  /** Open Question IDs that can still be answered from this task page. */
  openRequestIds?: readonly string[];
  /** Open Approval IDs that can still be declined from this task page. */
  openDeclineIds?: readonly string[];
  /** Leaves closed drafts to a host that keeps them while switching requests. */
  keepClosedDrafts?: boolean;
  requestPager?: RequestPager;
  voidedVerdict?: VoidedVerdict;
  onTakeBackVerdict?: (id: string) => void;
  taskRecord?: TaskRecord;
  nextAsk?: Ask;
  reviewers: readonly string[];
  /** Items for the selected result version. */
  tested: readonly Tested[];
  verifiedCount?: string;
  documents: readonly Doc[];
  files: readonly FileRecord[];
  adding?: TaskFileAdding;
  planSheet: string;
  details?: {
    next: string;
    decisions: readonly string[];
    deadEnds: readonly string[];
    notes: readonly string[];
  };
  content: {
    now?: NowContent;
    failed?: FailedContent;
    canceled?: CanceledContent;
    delivered?: DeliveredContent;
    planned?: PlannedContent;
    subtasks?: { items: readonly TaskReference[]; more?: string };
    history?: readonly HistoryChapter[];
  };
  navigate: (href: string) => void;
  onRetry: () => void;
  onLatest: () => void;
  /** `reviewRevision` is the review revision the reader decided on; the server refuses it once another verdict lands. */
  onVerdict: (
    verdict: Verdict,
    version: number,
    reason?: string,
    details?: DecisionDetails,
    reviewRevision?: number,
    direct?: boolean,
  ) => boolean | TaskRequestOutcome | Promise<boolean | TaskRequestOutcome>;
  onAnswer: TaskRequestAction<[ask: Ask, answer: TaskAnswer, channel: string]>;
  onApproval?: TaskRequestAction<[ask: Ask, decision: TaskApproval]>;
  onUndoAnswer: TaskRequestAction<[ask: Ask, answer: AnswerRecord]>;
  onReview: (reviewer: string) => void;
  onTest?: TaskRequestAction<
    [id: string, result: "passed" | "failed", evidence: string, version: number]
  >;
  onCancel: (reason: string) => void;
  onSuggest?: (words: string) => void;
  onWithdrawSuggestion?: (id: string) => void;
  onAskSponsor?: (topic: SponsorQuestionTopic, words: string) => void;
  quietPrompt?: string;
  quietSponsor?: ReactNode;
}

const settled: Record<Verdict, Pick<Scene, "status" | "tone">> = {
  accepted: { status: "accepted", tone: "ok" },
  changes: { status: "returned", tone: "risk" },
  declined: { status: "declined", tone: "quiet" },
};

function verdictReceipt(
  t: Translate,
  verdict: Verdict | null,
  version: number,
) {
  if (verdict === "accepted")
    return t("web.tasks.taskReview.youAcceptedVersion", { version });
  if (verdict === "changes")
    return t("web.tasks.taskReview.youAskedForChanges", { version });
  if (verdict === "declined")
    return t("web.tasks.taskReview.youDeclinedVersion", { version });
  return null;
}

function displayScene(
  t: Translate,
  props: TaskPageViewProps,
  base: Scene,
  answer: AnswerRecord | null,
  held: boolean,
  hasOtherWaiting = false,
): Scene {
  const { verdict, verdictReason, reviewer, cancelReason } = props;
  if (cancelReason)
    return {
      ...base,
      kind: "canceled",
      status: "canceled",
      tone: "quiet",
      word: t("web.tasks.taskPage.statusCanceled"),
      why: t("web.tasks.taskPage.youJustNow"),
      statusBy: base.viewer,
    };
  if (verdict)
    return {
      ...base,
      ...settled[verdict],
      word: t("web.tasks.taskReview.verdictWord", { verdict }),
      why:
        verdictReason ||
        (verdict === "accepted" && (props.ownAgentWork ?? props.isSponsor)
          ? t("web.tasks.taskReview.youJustNowOwnAgent", {
              first: personFirstName(base.viewer),
            })
          : t("web.tasks.taskPage.youJustNow")),
      statusBy: base.viewer,
      verdictChannel: t("web.tasks.taskPage.onTheWeb"),
      verdictOwnParty:
        verdict === "accepted" && (props.ownAgentWork ?? props.isSponsor),
    };
  if (reviewer)
    return {
      ...base,
      status: "to review",
      tone: "wait",
      word: t("web.tasks.taskReview.statusToReview"),
      why: reviewer,
      statusBy: reviewer,
    };
  if (
    answer &&
    !held &&
    !hasOtherWaiting &&
    answer.id === base.ask?.id &&
    !base.ask.optionOnly
  )
    return {
      ...base,
      status: "working",
      word: t("web.tasks.taskPage.statusWorking"),
      tone: "live",
      why:
        base.ask.kind === "approval"
          ? answer.words
          : t("web.tasks.taskPage.answerSent"),
    };
  return base;
}

export function useTaskRequestDrafts(
  spaceId: string,
  taskId: string,
  readOnly?: boolean,
) {
  const currentScope = `${spaceId}:${taskId}`;
  const [scope, setScope] = useState(currentScope);
  const [drafts, setDrafts] = useState<
    Record<
      string,
      {
        title: string;
        text: string;
        requestId: string;
        kind: "answer" | "approval";
        version?: number;
        payment?: boolean;
        wasReadOnly?: boolean;
      }
    >
  >({});
  if (scope !== currentScope) {
    setScope(currentScope);
    setDrafts({});
  } else if (
    readOnly &&
    Object.values(drafts).some((draft) => !draft.wasReadOnly)
  ) {
    setDrafts(
      Object.fromEntries(
        Object.entries(drafts).map(([id, draft]) => [
          id,
          { ...draft, wasReadOnly: true },
        ]),
      ),
    );
  }
  const restored = useKeptEntries(
    `task:${currentScope}`,
    drafts,
    setDrafts,
    null,
  );
  return [drafts, setDrafts, restored] as const;
}

export function useTask(
  props: TaskPageViewProps,
  paymentCapture: DecisionCapture,
  [requestDrafts, setRequestDrafts, restoredDrafts]: ReturnType<
    typeof useTaskRequestDrafts
  >,
) {
  const t = useTranslations();
  const brand = t("brand");
  const forgetDraft = useForgetKeptDraft();
  const {
    scene: base,
    version,
    stale,
    verdict = null,
    dialog: verdictDialog = null,
    previewFile = null,
    chapter,
    decidedNow = false,
    answerRecord: answer = null,
    stepUp = false,
    decisionOpen = false,
  } = props;
  const [tight, setTight] = useState(false);
  const [draftMode, setDraftMode] = useState<Mode>("ask");
  const [animateVerdict, setAnimateVerdict] = useState(false);
  const [chapterToken, setChapterToken] = useState(0);
  const [readingRequest, setReadingRequest] = useState<ReadingRequest>();
  const rootRef = useRef<HTMLElement | null>(null);
  const versionsHandler = useRef<(() => void) | null>(null);
  const pendingVersionsJump = useRef(false);
  const resultCommentsHeading = useId();
  useEffect(() => {
    return () => {
      pendingVersionsJump.current = false;
      versionsHandler.current = null;
    };
  }, []);
  const registerEarlierVersions = useCallback((fn: (() => void) | null) => {
    versionsHandler.current = fn;
    if (fn && pendingVersionsJump.current) {
      pendingVersionsJump.current = false;
      fn();
    }
  }, []);
  const [commentJump, setCommentJump] = useState(0);
  const handledCommentJump = useRef(0);
  const acceptedAnswers = useRef(new Set<string>());
  const acceptedUndo = useRef<string>(undefined);
  const latestRequestWrite = useRef(0);
  const [pendingRequests, setPendingRequests] = useState<ReadonlySet<string>>(
    new Set(),
  );
  const [checkDrafts, setCheckDrafts] = useState<
    Record<
      string,
      {
        itemTitle: string;
        version: number;
        outcome: "passed" | "failed";
        words: string;
      }
    >
  >({});
  const [requestError, setRequestError] = useState<{
    requestId: string;
    taskId: string;
    code?: string;
    outcomeKind?: "refused" | "pending";
    message: string;
  }>();
  const result = taskResultFor(
    props.result,
    props.spaceId,
    props.taskId,
    version,
  );
  const [reviewOpen, setReviewOpen] = useState(props.dialog != null);
  const [reviewKey, setReviewKey] = useState(0);
  const [pickedMode, setPickedMode] = useState<{
    version: number;
    mode: ReadingMode;
  }>();
  const [compareOpen, setCompareOpen] = useState(false);
  const tab =
    base.kind === "result" || base.kind === "delivered" ? "result" : props.tab;
  const writable = !!props.navigation.permissions?.has("write_content");
  const commentsReleased = isReleased("comments", props.navigation.released);
  const sourceComments =
    commentsReleased &&
    props.resultComments?.recordId === props.taskId &&
    (base.kind === "result" ||
      base.kind === "delivered" ||
      base.kind === "canceled" ||
      props.cancelReason)
      ? props.resultComments
      : undefined;
  const commentsReadOnly = !writable || props.availability === "read-only";
  const resultComments =
    sourceComments &&
    (commentsReadOnly
      ? {
          ...sourceComments,
          onSend: undefined,
          onEdit: undefined,
          onDelete: undefined,
          readOnlyReason:
            sourceComments.readOnlyReason ??
            t("web.tasks.taskPage.taskReadOnlyComments"),
        }
      : sourceComments);
  const phone = props.device === "phone";
  const linkedCanceledComment =
    phone && base.kind === "canceled"
      ? sourceComments?.linkedCommentId
      : undefined;
  const initialDetailsKey = props.initialDetails
    ? (props.focusVerdictId ?? "initial")
    : linkedCanceledComment;
  const [detailsOpen, setDetailsShown] = useState(
    initialDetailsKey !== undefined,
  );
  const [seenInitialDetailsKey, setSeenInitialDetailsKey] =
    useState(initialDetailsKey);
  if (initialDetailsKey !== seenInitialDetailsKey) {
    setSeenInitialDetailsKey(initialDetailsKey);
    if (initialDetailsKey !== undefined) setDetailsShown(true);
  }
  const { onDetailsOpenChange } = props;
  useLayoutEffect(() => {
    onDetailsOpenChange?.(detailsOpen);
  }, [detailsOpen, onDetailsOpenChange]);
  useLayoutEffect(() => {
    if (!sourceComments || tab !== "result") return;
    if (handledCommentJump.current === commentJump) return;
    const heading = document.getElementById(resultCommentsHeading);
    if (!heading) return;
    scrollResultComments(heading, phone);
    heading.focus({ preventScroll: true });
    handledCommentJump.current = commentJump;
  }, [
    commentJump,
    detailsOpen,
    phone,
    sourceComments,
    resultCommentsHeading,
    tab,
  ]);
  const latestVersion = props.latestVersion ?? (stale ? undefined : version);
  const readingMode: ReadingMode =
    pickedMode?.version === version
      ? pickedMode.mode
      : version > 1
        ? "changes"
        : "whole";
  const changeable =
    props.availability === "ready" && writable && !props.cancelReason;
  const canAct = changeable && props.canAct === true;
  const canCancelTask = changeable && props.canCancelTask === true;
  const isSponsor = props.isSponsor ?? false;
  const currentVerdict =
    verdict ??
    (base.status
      ? base.status === "accepted"
        ? "accepted"
        : base.status === "returned"
          ? "changes"
          : base.status === "declined"
            ? "declined"
            : null
      : null);
  const canAccept = canAct && props.canAccept && currentVerdict !== "accepted";
  const canRequestChanges = currentVerdict !== "changes";
  const isWorking = base.kind === "now" && base.status === "working";
  const quietPrompt =
    canAct && isSponsor
      ? (props.quietPrompt ?? props.content.now?.quietPrompt)
      : undefined;
  const waiting = verdict ? props.nextAsk : base.ask;
  const request =
    waiting?.spaceId === props.spaceId &&
    waiting.taskId === props.taskId &&
    ((waiting.kind !== "answer" && waiting.kind !== "approval") ||
      (waiting.version !== undefined && waiting.version > 0))
      ? waiting
      : undefined;
  const canAnswer =
    canAct &&
    props.canAnswer === true &&
    request?.canDecide !== false &&
    (request?.forReader !== undefined
      ? request.forReader
      : request?.answerer === undefined ||
        isAskForReader(request, base.viewer));
  const canDecideResult =
    canAct &&
    (Boolean(result) ||
      matchesLiveTaskResult(
        props.liveResult,
        props.spaceId,
        props.taskId,
        version,
        props.liveResult?.reviewRevision,
      )) &&
    currentVerdict !== "declined" &&
    (props.canDecideResult ??
      (canAccept || (canAnswer && request?.kind === "verdict")));
  const [authority, setAuthority] = useState({
    canAct,
    canCancelTask,
    canDecideResult,
  });
  if (
    authority.canAct !== canAct ||
    authority.canCancelTask !== canCancelTask ||
    authority.canDecideResult !== canDecideResult
  ) {
    setAuthority({ canAct, canCancelTask, canDecideResult });
    if (
      ((authority.canAct && !canAct) ||
        (authority.canCancelTask && !canCancelTask) ||
        (authority.canDecideResult && !canDecideResult)) &&
      draftMode !== "cancel"
    )
      setDraftMode("ask");
  }
  const chosenMode = props.mode ?? draftMode;
  const [cancelKept, setCancelKept] = useState(false);
  if (chosenMode === "cancel" && canCancelTask && !cancelKept)
    setCancelKept(true);
  if (chosenMode !== "cancel" && cancelKept) setCancelKept(false);
  const allowed =
    chosenMode === "cancel"
      ? canCancelTask || props.readOnly || cancelKept
      : chosenMode === "changes"
        ? canDecideResult && canRequestChanges
        : chosenMode === "decline"
          ? canDecideResult
          : canAct;
  const mode = allowed ? chosenMode : "ask";
  const [decisionErrorState, setDecisionErrorState] = useState<{
    key: string;
    message: string;
  }>();
  const clearVerdictError = () => {
    if (decisionErrorState !== undefined) setDecisionErrorState(undefined);
    props.onClearDecisionError?.();
  };
  const rawSetMode = props.onModeChange ?? setDraftMode;
  const setMode = (next: Mode) => {
    clearVerdictError();
    rawSetMode(next);
  };
  const openDecision = (next: boolean) => {
    if (next !== decisionOpen) clearVerdictError();
    props.onDecisionOpenChange(next);
  };
  const setTab = props.onTabChange;
  const canRequestReview =
    canAct &&
    props.canRequestReview === true &&
    isUnrequestedDelivery(base) &&
    request?.kind !== "verdict";
  const decisionAsk =
    canAct &&
    (canAnswer || request?.kind === "prompt") &&
    (request?.kind !== "verdict" || canDecideResult)
      ? request
      : undefined;
  const scopedAnswer =
    answer &&
    request &&
    answer.id === request.id &&
    answer.taskId === props.taskId &&
    answer.spaceId === props.spaceId &&
    answer.requestVersion === request.version
      ? answer
      : null;
  const approvalAsk = request?.kind === "approval" ? request : undefined;
  const approval = approvalAsk?.approval;
  const approvalVersion = approvalAsk?.version;
  const paymentIdentity = (id: string, version: number) =>
    viewStateKey(props.namespace, props.spaceId, props.taskId, id, version);
  const paymentKey =
    approvalAsk && approvalVersion
      ? paymentIdentity(approvalAsk.id, approvalVersion)
      : undefined;
  const paymentAccepted =
    !!paymentKey && paymentCapture.accepted.has(paymentKey);
  const approvalDecisions = approvalVersion
    ? (approval?.decisions?.filter(
        ({ bound }) => bound.version === approvalVersion,
      ) ?? [])
    : [];
  const approvalFor = (
    operation: TaskApproval["operation"],
    focused: boolean,
  ) =>
    decisionAsk?.kind === "approval" &&
    decisionAsk.canDecide !== false &&
    (decisionAsk.forReader ?? true) &&
    approvalDecisions.some(
      (decision) =>
        decision.operation === operation &&
        requiresInboxHandoff(decision) === focused,
    );
  const canDirectApprove =
    !scopedAnswer &&
    !!props.onApproval &&
    approvalFor("approve_request", false);
  const canDirectDecline =
    !scopedAnswer &&
    !!props.onApproval &&
    approvalFor("decline_request", false);
  const canApprovePayment = !paymentAccepted && canDirectApprove;
  const canDeclinePayment = !paymentAccepted && canDirectDecline;
  const focus = props.approvalStepUp;
  const focusState =
    focus?.view.state === "pending" || focus?.view.state === "decided"
      ? focus.view
      : undefined;
  const focusRequest = focusState?.request;
  const terms =
    focusRequest?.subject.kind === "gate" ? focusRequest.subject : undefined;
  const focusVersion = terms?.authority?.version;
  const focusIdentity =
    focus && focusVersion
      ? paymentIdentity(focus.requestId, focusVersion)
      : undefined;
  const previouslyAcceptedFocus =
    !!focusIdentity && paymentCapture.accepted.has(focusIdentity);
  const [focusKey, setFocusKey] = useState(
    stepUp
      ? (paymentKey ?? (previouslyAcceptedFocus ? focusIdentity : undefined))
      : undefined,
  );
  const focusMatches =
    !!focus &&
    !!terms &&
    !!focusIdentity &&
    props.navigation.permissions?.has("read_content") &&
    routeIsVisible(props.navigation, "step_up_link") &&
    focus.targetId === props.taskId &&
    focus.spaceId === props.spaceId &&
    focus.namespace === props.namespace &&
    focusRequest?.id === focus.requestId &&
    focusRequest.namespace === props.namespace &&
    focusRequest.target.section === "tasks" &&
    focusRequest.target.spaceId === props.spaceId &&
    focusRequest.target.objectId === props.taskId &&
    focusRequest.target.objectKey === props.taskKey &&
    terms.authority?.requestId === focus.requestId;
  const currentPaymentFocus = focusMatches && paymentKey === focusIdentity;
  const currentFocus =
    currentPaymentFocus &&
    approval &&
    terms.amount === approval.amount &&
    terms.payee === approval.payee &&
    terms.period === approval.period &&
    terms.gate === (approval.gate ?? "");
  const frameBase = useContext(FrameWebBase);
  const canFocusPayment =
    !!focus &&
    !!currentFocus &&
    focus.canDecide &&
    approvalFor("approve_request", true);
  const canAcceptFocusedPayment =
    canFocusPayment &&
    !paymentAccepted &&
    !scopedAnswer &&
    focusState?.state === "pending";
  const approvalHandoff =
    !paymentAccepted &&
    !scopedAnswer &&
    !canFocusPayment &&
    approvalFor("approve_request", true) &&
    isReleased("step_up", props.navigation.released)
      ? allowedRouteHref(
          props.webBase ?? frameBase,
          props.navigation,
          approval?.stepUpHref,
          ["request_link", "goal_link", "step_up_link"],
          { spaceId: props.spaceId },
        )
      : undefined;
  const decidedFocus =
    focusMatches &&
    focusState?.state === "decided" &&
    (currentPaymentFocus || (!request && focusKey === focusIdentity));
  const approvalStepUp =
    focus &&
    focusState &&
    focusRequest &&
    terms?.authority &&
    (canFocusPayment || decidedFocus)
      ? {
          ...focus,
          canDecide: canAcceptFocusedPayment,
          focusReceipt: focus.focusReceipt || previouslyAcceptedFocus,
          view: {
            ...focusState,
            request: {
              ...focusRequest,
              subject: {
                ...terms,
                authority: {
                  ...terms.authority,
                  decisions: approvalDecisions.filter(
                    (decision) =>
                      decision.operation === "approve_request" &&
                      requiresInboxHandoff(decision),
                  ),
                },
              },
            },
          },
        }
      : undefined;
  const approvalKey =
    approvalAsk &&
    viewStateKey(
      paymentKey,
      approvalAsk.title,
      approval?.amount,
      approval?.payee,
      approval?.period,
      ...(approval?.values?.map(({ name, value }) =>
        viewStateKey(name, value),
      ) ?? []),
      ...(approval?.preview ?? []),
      approval?.gate,
      approval?.goalHref,
      canDirectApprove,
      canDirectDecline,
      canFocusPayment,
      approvalHandoff,
    );
  if (focusKey !== undefined && request && focusKey !== paymentKey)
    setFocusKey(undefined);
  const setStepUp = (open: boolean) => {
    if (open && !canAcceptFocusedPayment) return;
    setFocusKey(open ? paymentKey : undefined);
    props.onStepUpChange(open);
  };
  function acceptPayment(run: () => void) {
    if (paymentKey && paymentCapture.claim(paymentKey)) run();
  }
  const requestFailure =
    request &&
    requestError &&
    requestError.taskId === props.taskId &&
    requestError.requestId === request.id
      ? requestError.message
      : undefined;
  const taskConflictNotice =
    !requestFailure &&
    requestError &&
    requestError.taskId === props.taskId &&
    requestError.code &&
    requestError.code !== "unavailable"
      ? requestError.message
      : undefined;

  const answerKey = request && viewStateKey(request.id, request.version);
  useLayoutEffect(() => {
    if (answerKey && !scopedAnswer && acceptedUndo.current === answerKey) {
      acceptedAnswers.current.delete(answerKey);
      acceptedUndo.current = undefined;
    }
  }, [answerKey, scopedAnswer]);
  const answerRecord = decisionAsk ? scopedAnswer : null;
  const held = Boolean(
    answerRecord &&
    (decisionAsk?.kind !== "answer" ||
      decisionAsk.options?.some(({ id }) => id === answerRecord.optionId)) &&
    (props.undoable ?? answerRecord.due !== undefined),
  );
  const ask = answerRecord && !held ? undefined : decisionAsk;
  const openAnswerIds =
    props.openRequestIds ?? (ask?.kind === "answer" ? [ask.id] : []);
  const openDeclineIds =
    props.openDeclineIds ??
    (ask?.kind === "approval" && (canDeclinePayment || paymentAccepted)
      ? [ask.id]
      : []);
  const [draftScope, setDraftScope] = useState(
    `${props.spaceId}:${props.taskId}`,
  );
  const currentDraftScope = `${props.spaceId}:${props.taskId}`;
  if (draftScope !== currentDraftScope) {
    setDraftScope(currentDraftScope);
    setCheckDrafts({});
  }
  const readOnlyRequestDrafts = Object.entries(requestDrafts).flatMap(
    ([id, draft]) =>
      draft.text.trim() &&
      (draft.kind === "answer" ||
        draft.wasReadOnly ||
        !openDeclineIds.includes(id)) &&
      !(draft.kind === "answer"
        ? openAnswerIds.includes(id) || props.lostReplies?.has(id)
        : openDeclineIds.includes(id) || (ask?.id === id && paymentAccepted))
        ? [{ id, ...draft }]
        : [],
  );
  useForgetOnLeave(
    props.keepClosedDrafts ? [] : readOnlyRequestDrafts.map(({ id }) => id),
  );
  function discardRequestDraft(requestId: string) {
    setRequestDrafts((current) =>
      requestId in current
        ? Object.fromEntries(
            Object.entries(current).filter(([id]) => id !== requestId),
          )
        : current,
    );
  }
  const { tested } = props;
  const canCheck =
    canAct && Boolean(props.onTest) && version === latestVersion && !stale;
  const readOnlyCheckDrafts = Object.entries(checkDrafts).flatMap(
    ([key, draft]) =>
      draft.words.trim() && (!canCheck || draft.version !== version)
        ? [{ key, ...draft }]
        : [],
  );
  const hasDraft =
    readOnlyRequestDrafts.length > 0 ||
    Object.values(checkDrafts).some((draft) => Boolean(draft.words.trim())) ||
    openDeclineIds.some((id) => Boolean(requestDrafts[id]?.text)) ||
    openAnswerIds.some((id) => Boolean(requestDrafts[id]?.text));
  useDraftMoveHold(hasDraft);
  const supplementVerdicts =
    canDecideResult &&
    !stale &&
    version === latestVersion &&
    (currentVerdict === "accepted" ||
      currentVerdict === "changes" ||
      (base.kind === "delivered" && decisionAsk?.kind !== "verdict") ||
      (base.kind === "result" && !decisionAsk));
  const reviewFromLink =
    decisionOpen &&
    decisionAsk?.kind === "verdict" &&
    canDecideResult &&
    (base.kind === "result" || base.kind === "delivered") &&
    !props.embedded;
  if (reviewFromLink && !reviewOpen) setReviewOpen(true);
  const reviewRequested = reviewOpen || verdictDialog !== null;
  const [reviewKept, setReviewKept] = useState(false);
  const [reviewConflict, setReviewConflict] = useState<string>();
  if (reviewRequested && canDecideResult && !reviewKept) setReviewKept(true);
  if (!reviewRequested && reviewKept) setReviewKept(false);
  if (!reviewRequested && reviewConflict) setReviewConflict(undefined);
  const reviewReadOnly =
    Boolean(props.readOnly) ||
    Boolean(reviewConflict) ||
    (reviewKept && !canDecideResult);
  const liveRevision =
    props.liveResult &&
    matchesLiveTaskResult(
      props.liveResult,
      props.spaceId,
      props.taskId,
      version,
    )
      ? props.liveResult.reviewRevision
      : undefined;
  const [reviewBinding, setReviewBinding] = useState<{
    version: number;
    revision?: number;
  }>();
  if (!reviewRequested && reviewBinding) setReviewBinding(undefined);
  else if (reviewRequested && !reviewBinding && canDecideResult && !stale)
    setReviewBinding({ version, revision: liveRevision });
  // The review sheet remounts when the window crosses a phone width, so its choices live here.
  const [reviewDraft, setReviewDraft] = useState<ReviewDraft>();
  if (!reviewRequested && reviewDraft) setReviewDraft(undefined);
  const reviewChanged =
    reviewRequested &&
    reviewBinding !== undefined &&
    !props.pendingVerdict &&
    (reviewBinding.version !== version ||
      reviewBinding.revision !== liveRevision);
  const hasOtherWaiting =
    (props.requestPager !== undefined && props.requestPager.total > 1) ||
    base.facts.some(
      ({ id }) =>
        id.startsWith("wait-") &&
        id.toLowerCase() !== `wait-${(scopedAnswer?.id ?? "").toLowerCase()}`,
    );
  const display = displayScene(
    t,
    props,
    base,
    scopedAnswer,
    held,
    hasOtherWaiting,
  );
  const decidedReview =
    currentVerdict === "accepted" ||
    currentVerdict === "changes" ||
    currentVerdict === "declined";
  const resolvedFacts = decidedReview
    ? display.facts.filter(
        (fact) =>
          fact.id !== "wait" &&
          (!request?.id || fact.id !== `wait-${request.id}`),
      )
    : display.facts;
  const trimmedDisplay =
    resolvedFacts.length === display.facts.length
      ? display
      : { ...display, facts: resolvedFacts };
  const scene =
    base.kind !== "delivered" &&
    !canAnswer &&
    request?.kind === "verdict" &&
    request.answerer &&
    !verdict &&
    !base.verdictChannel
      ? {
          ...trimmedDisplay,
          why:
            props.waitingOnReviewer ??
            t("web.tasks.taskReview.waitingOnPersonForReview", {
              name: request.answerer,
            }),
        }
      : trimmedDisplay;

  const historyRequest: HistoryRequest | undefined =
    chapter === undefined ? undefined : { chapter, token: chapterToken };
  const resultFile =
    props.resultFile !== undefined && hasResultDocument(props.resultFile)
      ? props.resultFile
      : undefined;

  function openHistory(chapter: number) {
    setTab("result");
    setDetailsOpen(false);
    setReviewOpen(false);
    setCompareOpen(false);
    openDecision(false);
    setChapterToken((token) => token + 1);
    props.onChapterChange(chapter);
  }

  function bringLatest() {
    if (latestVersion !== undefined) props.onVersionChange(latestVersion);
    props.onLatest();
  }

  function rebindReview() {
    setReviewBinding(undefined);
    setReviewConflict(undefined);
    setReviewKey((key) => key + 1);
  }

  function latest() {
    if (stale && latestVersion === undefined) {
      props.onLatest();
      return;
    }
    props.onClearDecisionError?.();
    setCompareOpen(false);
    rebindReview();
    bringLatest();
  }

  function closeReview() {
    props.onDialogChange(null);
    setReviewOpen(false);
    openDecision(false);
    setMode("ask");
  }

  function reviewLatest() {
    if (!canDecideResult) {
      closeReview();
      return;
    }
    setReviewOpen(true);
    latest();
  }

  function openReview(chosen: Verdict | null = null) {
    if (!canDecideResult) return;
    props.onClearDecisionError?.();
    setDetailsOpen(false);
    setMode("ask");
    setCompareOpen(false);
    setReviewOpen(true);
    rebindReview();
    if (chosen) props.onDialogChange(chosen);
    else if (verdictDialog !== null) props.onDialogChange(null);
    if (stale || (latestVersion !== undefined && version !== latestVersion))
      bringLatest();
  }

  const attempted = useRef<string | undefined>(undefined);
  const permissionKey = props.navigation.permissions
    ? [...props.navigation.permissions].sort().join(",")
    : "";
  const resultEditorKey = viewStateKey(
    props.taskId,
    version,
    props.liveResult?.reviewRevision,
    request?.id,
    currentVerdict,
    canDecideResult,
    canAccept,
    canRequestChanges,
    props.availability,
    permissionKey,
    base.viewer,
  );
  const [trackedEditorKey, setTrackedEditorKey] = useState(resultEditorKey);
  if (trackedEditorKey !== resultEditorKey) {
    setTrackedEditorKey(resultEditorKey);
    if (draftMode === "changes" || draftMode === "decline") {
      setDraftMode("ask");
    }
    if (decisionErrorState !== undefined) {
      setDecisionErrorState(undefined);
    }
  }
  const decisionError =
    decisionErrorState?.key === resultEditorKey
      ? decisionErrorState.message
      : undefined;
  useEffect(() => {
    attempted.current = undefined;
  }, [resultEditorKey]);
  const prevEditorKey = useRef(resultEditorKey);
  const { onClearDecisionError, onDialogChange, onModeChange } = props;
  useEffect(() => {
    const changed = prevEditorKey.current !== resultEditorKey;
    prevEditorKey.current = resultEditorKey;
    if (changed) onClearDecisionError?.();
    const dialogBlocked =
      !canDecideResult ||
      (verdictDialog === "accepted" && !canAccept) ||
      (verdictDialog === "changes" && !canRequestChanges);
    if (
      !props.readOnly &&
      !reviewKept &&
      verdictDialog !== null &&
      dialogBlocked
    ) {
      onDialogChange(null);
    }
    const modeBlocked =
      !canDecideResult || (props.mode === "changes" && !canRequestChanges);
    if (
      (props.mode === "changes" || props.mode === "decline") &&
      (changed || modeBlocked)
    ) {
      onModeChange?.("ask");
    }
  }, [
    resultEditorKey,
    canDecideResult,
    canAccept,
    canRequestChanges,
    verdictDialog,
    reviewOpen,
    reviewKept,
    props.mode,
    props.readOnly,
    onClearDecisionError,
    onDialogChange,
    onModeChange,
  ]);
  function decide(
    next: Verdict,
    reason?: string,
    _pointer?: boolean,
    details?: DecisionDetails,
    direct?: boolean,
  ) {
    const decline =
      next === "declined"
        ? taskDeclineDetails(details, scene.key, props.duplicateTaskKeys)
        : undefined;
    if (next === "declined" && !decline && canDecideResult) {
      props.onClearDecisionError?.();
      setDecisionErrorState({
        key: resultEditorKey,
        message: t("web.tasks.taskReview.chooseDuplicateReason"),
      });
      return;
    }
    const isDirect = Boolean(direct);
    const hasFailedDocs = Boolean(props.failedDocuments?.length);
    const hasUnread =
      next === "accepted" &&
      unreadResultPart(
        {
          spaceId: scene.spaceId,
          scene,
          content: props.content,
          documents: props.documents,
          files: props.files,
          failedDocuments: props.failedDocuments ?? [],
          reading: props.reading,
          version,
        },
        version,
      ) !== undefined;
    if (
      props.pendingVerdict ||
      !canDecideResult ||
      stale ||
      (!isDirect && reviewConflict) ||
      (!isDirect && reviewChanged) ||
      (!isDirect && reviewRequested && !reviewBinding) ||
      version !== latestVersion ||
      (next === "accepted" &&
        (!canAccept || compareOpen || hasFailedDocs || hasUnread)) ||
      (next === "changes" && (!canRequestChanges || !reason?.trim())) ||
      attempted.current === resultEditorKey
    )
      return;
    attempted.current = resultEditorKey;
    clearVerdictError();
    const finishSuccess = () => {
      forgetDraft(`${scene.id}:${String(version)}`);
      setAnimateVerdict(!document.activeElement?.matches(":focus-visible"));
      setMode("ask");
      openDecision(false);
      props.onDialogChange(null);
      setReviewOpen(false);
    };
    const outcome = props.onVerdict(
      next,
      version,
      next === "declined" ? undefined : reason,
      decline ?? details,
      reviewBinding ? reviewBinding.revision : liveRevision,
      isDirect,
    );
    if (typeof outcome === "boolean") {
      if (!outcome) {
        attempted.current = undefined;
        props.onVersionChange(latestVersion);
        setMode("ask");
        return;
      }
      finishSuccess();
      return;
    }
    void Promise.resolve(outcome).then(
      (answer) => {
        if (answer === true || (typeof answer === "object" && answer.ok)) {
          finishSuccess();
          return;
        }
        attempted.current = undefined;
        if (answer === false) {
          props.onVersionChange(latestVersion);
          setMode("ask");
          return;
        }
        if (answer.conflict === "already_decided") {
          closeReview();
          return;
        }
        if (answer.conflict === "version_changed") {
          setMode("ask");
          if (!isDirect) setReviewConflict(answer.error);
          setDecisionErrorState({
            key: resultEditorKey,
            message: answer.error,
          });
          return;
        }
        setDecisionErrorState({
          key: resultEditorKey,
          message: answer.error,
        });
      },
      () => {
        attempted.current = undefined;
        setDecisionErrorState({
          key: resultEditorKey,
          message: t("web.tasks.taskReview.saveVerdictFailed", { brand }),
        });
      },
    );
  }

  function runRequestWrite(
    run: () => unknown,
    onFailure: () => void,
    fallback: string,
    onSuccess?: () => void,
  ) {
    const requestId = request?.id;
    if (!requestId) return;
    const taskId = props.taskId;
    const write = ++latestRequestWrite.current;
    setRequestError(undefined);
    setPendingRequests((current) => new Set(current).add(requestId));
    const finish = () => {
      setPendingRequests((current) => {
        const next = new Set(current);
        next.delete(requestId);
        return next;
      });
    };
    const release = (
      message: string,
      code?: string,
      outcomeKind?: "refused" | "pending",
    ) => {
      onFailure();
      if (latestRequestWrite.current === write)
        setRequestError({ requestId, taskId, code, outcomeKind, message });
    };
    try {
      void Promise.resolve(run())
        .then(
          (outcome) => {
            if (isFailedRequestOutcome(outcome)) {
              release(outcome.error, outcome.code, outcome.outcomeKind);
            } else {
              onSuccess?.();
            }
          },
          () => {
            release(fallback);
          },
        )
        .finally(finish);
    } catch {
      release(fallback);
      finish();
    }
  }

  function hasResultDocument(id: string) {
    return (
      (scene.kind === "result" || scene.kind === "delivered") &&
      props.documents.some((doc) => doc.id === id)
    );
  }

  function revealInReader(id: string, place?: string) {
    if (!hasResultDocument(id)) return;
    setCompareOpen(false);
    props.onPreviewFileChange(null);
    props.onResultFileChange(id);
    setReadingRequest((prior) => ({
      id,
      place,
      token: (prior?.token ?? 0) + 1,
    }));
  }

  function onResultPage(id: string) {
    return (
      (base.kind === "result" || base.kind === "delivered") &&
      !props.embedded &&
      (props.documents.some((doc) => doc.id === id) ||
        props.files.some((file) => file.id === id && file.group === "review"))
    );
  }

  function showDetails(open: boolean) {
    setDetailsShown(open);
  }

  function setDetailsOpen(open: boolean) {
    if (!open && previewFile && !onResultPage(previewFile))
      props.onPreviewFileChange(null);
    showDetails(open);
  }

  function openFilePreview(id: string) {
    setCompareOpen(false);
    props.onPreviewFileChange(id);
    if (base.kind !== "result" && base.kind !== "delivered") setTab("files");
    else if (!props.embedded) showDetails(!onResultPage(id));
  }

  function openResultFile({ id, place }: FileRecord) {
    props.onChapterChange(undefined);
    openDecision(false);
    setDetailsOpen(false);
    if (!hasResultDocument(id)) {
      openFilePreview(id);
      return;
    }
    setTab("result");
    revealInReader(id, place);
  }

  return {
    ...props,
    result,
    resultEditorKey,
    decisionError: decisionError ?? reviewConflict ?? props.decisionError,
    clearDecisionError: clearVerdictError,
    requestError: requestFailure,
    requestOutcomeKind: requestError?.outcomeKind,
    taskConflictNotice,
    requestPending: Boolean(
      request &&
      (pendingRequests.has(request.id) || props.lostReplies?.has(request.id)),
    ),
    draftRestored: restoredDrafts.has(decisionAsk?.id ?? ""),
    answerDraft:
      decisionAsk?.kind === "answer"
        ? requestDrafts[decisionAsk.id]?.text
        : undefined,
    approvalDraft:
      ask?.kind === "approval" && requestDrafts[ask.id]?.version === ask.version
        ? requestDrafts[ask.id]?.text
        : undefined,
    readOnlyRequestDrafts,
    discardRequestDraft,
    setRequestDraft(ask: Ask, text: string) {
      const { id, kind, title, version, approval } = ask;
      if (kind !== "answer" && kind !== "approval") return;
      setRequestDrafts((current) =>
        current[id]?.text === text && current[id].version === version
          ? current
          : {
              ...current,
              [id]: {
                requestId: id,
                title,
                text,
                kind,
                version,
                payment: Boolean(approval?.amount && !approval.values?.length),
              },
            },
      );
    },
    requestPager: props.requestPager
      ? {
          ...props.requestPager,
          onPrevious: () => {
            setRequestError(undefined);
            props.requestPager?.onPrevious();
          },
          onNext: () => {
            setRequestError(undefined);
            props.requestPager?.onNext();
          },
        }
      : undefined,
    approvalPending: paymentAccepted,
    phone,
    buttonSize: phone ? ("touch" as const) : ("lg" as const),
    tight: tight && !phone,
    setTight,
    latestVersion,
    latest,
    readingMode,
    setReadingMode(next: ReadingMode) {
      setPickedMode({ version, mode: next });
    },
    compareOpen,
    openCompare() {
      setDetailsOpen(false);
      setCompareOpen(true);
    },
    closeCompare() {
      setCompareOpen(false);
    },
    chooseChoice(choice: ResultChoice) {
      setCompareOpen(false);
      if (props.onSelectChoice) props.onSelectChoice(choice.key);
      else props.onVersionChange(choice.version);
    },
    scene,
    ask,
    decisionAsk,
    answerRecord,
    answerNote: props.answerNote,
    verdictStatus: props.verdictStatus,
    stepUp: stepUp && !!approvalStepUp && focusKey === focusIdentity,
    approvalStepUp,
    canAcceptFocusedPayment,
    decideFocusedPayment(intent: StepUpDecision) {
      if (
        !canAcceptFocusedPayment ||
        intent.action !== "confirm" ||
        intent.operation !== "approve_request" ||
        intent.requestId !== approvalAsk.id ||
        intent.version !== approvalVersion
      )
        return;
      acceptPayment(() => {
        focus.onDecide(intent);
      });
    },
    approvalKey,
    approvalHandoff,
    canApprovePayment,
    canDeclinePayment,
    decidePayment(operation: TaskApproval["operation"], reason?: string) {
      if (
        !decisionAsk ||
        decisionAsk.kind !== "approval" ||
        !approvalVersion ||
        answerRecord ||
        (operation === "approve_request"
          ? !canApprovePayment
          : !canDeclinePayment)
      )
        return;
      const key = paymentKey;
      const payload: TaskApproval =
        operation === "approve_request"
          ? { operation, version: approvalVersion }
          : {
              operation,
              version: approvalVersion,
              reason: reason?.trim() || undefined,
            };
      acceptPayment(() => {
        runRequestWrite(
          () => props.onApproval?.(decisionAsk, payload),
          () => {
            if (key) paymentCapture.release(key);
          },
          t("web.tasks.taskPage.saveDecisionFailed", { brand }),
          () => {
            discardRequestDraft(decisionAsk.id);
            forgetDraft(decisionAsk.id);
          },
        );
      });
    },
    setStepUp,
    focusVerdictId: props.focusVerdictId,
    viewerId: props.viewerId,
    notMeError: props.notMeError,
    pendingTakeBackVerdictId: props.pendingTakeBackVerdictId,
    takeBackVerdict: (id?: string) => {
      if (
        canAct &&
        id &&
        props.takeBackVerdictIds?.includes(id) &&
        props.onTakeBackVerdict
      )
        return () => props.onTakeBackVerdict?.(id);
    },
    verdict,
    verdictDialog,
    supplementVerdicts,
    showVerdictDialog: (next: Verdict) => {
      if (
        !supplementVerdicts ||
        (next === "accepted" && !canAccept) ||
        (next === "changes" && !canRequestChanges)
      )
        return;
      openReview(next);
    },
    closeVerdictDialog: closeReview,
    decidedNow,
    animateVerdict,
    mode,
    setMode,
    showDecision: decisionOpen,
    openDecision,
    canAct,
    canAccept: canAccept && canDecideResult,
    canDecideResult,
    canRequestChanges,
    canRequestReview,
    canCancelTask,
    isSponsor,
    isWorking,
    quietPrompt,
    quietSponsor: canAct ? props.quietSponsor : undefined,
    sponsorQuestions: props.sponsorQuestions ?? [],
    askSponsor(topic: SponsorQuestionTopic, words: string) {
      if (canAct && !isSponsor && words.trim())
        props.onAskSponsor?.(topic, words.trim());
    },
    receipt:
      base.answerAlready ??
      (base.kind === "result" ? verdictReceipt(t, verdict, version) : null),
    decide,
    answer(
      ask: Ask,
      input: TaskAnswer,
      channel = t("web.tasks.taskPage.onTheWeb"),
    ) {
      if (
        !decisionAsk ||
        decisionAsk.kind !== "answer" ||
        answerRecord ||
        ask.id !== decisionAsk.id ||
        ask.version !== decisionAsk.version ||
        ask.taskId !== props.taskId ||
        ask.spaceId !== props.spaceId
      )
        return;
      if (
        "optionId" in input &&
        !decisionAsk.options?.some(({ id }) => id === input.optionId)
      )
        return;
      if ("text" in input && !input.text.trim()) return;
      if (!answerKey || acceptedAnswers.current.has(answerKey)) return;
      const key = answerKey;
      acceptedAnswers.current.add(key);
      runRequestWrite(
        () => props.onAnswer(decisionAsk, input, channel),
        () => {
          acceptedAnswers.current.delete(key);
        },
        t("web.tasks.taskPage.saveAnswerFailed", { brand }),
        "text" in input
          ? () => {
              discardRequestDraft(ask.id);
              forgetDraft(ask.id);
            }
          : undefined,
      );
    },
    undo: () => {
      if (!held || !decisionAsk || !answerRecord) return;
      if (!answerKey || acceptedUndo.current === answerKey) return;
      const key = answerKey;
      acceptedUndo.current = key;
      runRequestWrite(
        () => props.onUndoAnswer(decisionAsk, answerRecord),
        () => {
          if (acceptedUndo.current === key) acceptedUndo.current = undefined;
        },
        t("web.tasks.taskPage.undoAnswerFailed", { brand }),
      );
    },
    undoable: held,
    tab,
    setTab,
    detailsOpen,
    setDetailsOpen,
    reviewOpen:
      reviewRequested &&
      (canDecideResult || reviewChanged || props.readOnly || reviewKept),
    reviewReadOnly,
    reviewConflict,
    readOnly: props.readOnly,
    reviewKey,
    reviewVersion: reviewBinding?.version ?? version,
    reviewRevision: reviewBinding?.revision,
    reviewDraft,
    setReviewDraft,
    reviewChanged,
    reviewLatest,
    currentVerdict,
    openReview: (initial?: Verdict | null) => {
      openReview(initial ?? null);
    },
    failedDocuments: props.failedDocuments ?? [],
    previewFile,
    resultFile,
    adding: props.adding,
    hasResultDocument,
    onResultPage,
    openFilePreview,
    closeFilePreview: () => {
      props.onPreviewFileChange(null);
    },
    showSummary: () => {
      props.onPreviewFileChange(null);
      props.onResultFileChange("");
      setReadingRequest((prior) => ({
        id: ":summary",
        token: (prior?.token ?? 0) + 1,
      }));
    },
    tested,
    verifiedCount: props.verifiedCount,
    canCheck,
    checkRecovery: props.checkRecovery,
    checkDrafts,
    readOnlyCheckDrafts,
    setCheckDraft(item: Tested, outcome: "passed" | "failed", words: string) {
      const key = `${String(version)}:${item.id}`;
      setCheckDrafts((current) =>
        current[key]?.outcome === outcome && current[key].words === words
          ? current
          : {
              ...current,
              [key]: {
                itemTitle: item.title,
                version,
                outcome,
                words,
              },
            },
      );
    },
    discardCheckDraft(
      key: string,
      only?: { outcome: "passed" | "failed"; words: string },
    ) {
      setCheckDrafts((current) => {
        const entry = current[key];
        if (
          !entry ||
          (only &&
            (entry.outcome !== only.outcome || entry.words !== only.words))
        )
          return current;
        return Object.fromEntries(
          Object.entries(current).filter(([id]) => id !== key),
        );
      });
    },
    record(id: string, result: "passed" | "failed", words: string) {
      const item = tested.find((entry) => entry.id === id);
      if (!canCheck || !item) return;
      return props.onTest?.(id, result, words.trim(), version);
    },
    headline:
      verdict || base.status === "returned" || base.status === "accepted"
        ? (base.headline ?? null)
        : null,
    reviewer: props.reviewer ?? null,
    resultParts: props.resultParts,
    askForReview: (name: string) => {
      if (!canRequestReview || !props.reviewers.includes(name)) return;
      setMode("ask");
      props.onReview(name);
    },
    cancel: (reason: string) => {
      if (!canCancelTask || !reason.trim()) return;
      props.onCancel(reason.trim());
    },
    cancelReason: props.cancelReason ?? "",
    filing: props.filing,
    fileComments: commentsReleased ? props.fileComments : undefined,
    comments: commentsReleased ? base.comments : 0,
    resultComments,
    resultCommentsHeading,
    commentJump,
    openResultComments: () => {
      setCompareOpen(false);
      props.onTabChange("result");
      if (phone && base.kind === "canceled") showDetails(true);
      setCommentJump((current) => current + 1);
    },
    historyRequest,
    openHistory,
    closeHistory: () => {
      props.onChapterChange(undefined);
    },
    whenAppeared: (id: string) => {
      const chapter = props.historyLocations?.[id];
      if (chapter !== undefined) openHistory(chapter);
    },
    readingFileRequest:
      readingRequest?.id === resultFile || readingRequest?.id === ":summary"
        ? readingRequest
        : undefined,
    rootRef,
    bindRoot: (node: HTMLElement | null) => {
      rootRef.current = node;
    },
    registerEarlierVersions,
    openEarlierVersions: () => {
      const handler = versionsHandler.current;
      if (handler) {
        pendingVersionsJump.current = false;
        handler();
        return;
      }
      pendingVersionsJump.current = true;
      if (phone) showDetails(true);
    },
    focusReview: () => {
      showDetails(false);
      requestAnimationFrame(() => {
        const heading = rootRef.current?.querySelector<HTMLElement>(
          "[data-task-heading]",
        );
        if (!heading) return;
        heading.scrollIntoView({ block: "start" });
        heading.focus({ preventScroll: true });
      });
    },
    openResultFile,
    revealInReader,
  };
}

export type TaskView = ReturnType<typeof useTask>;

export function checkedWords(items: readonly Tested[], t: Translate) {
  const checked = items.filter(({ state }) => state === "passed").length;
  return t("web.tasks.taskReview.checkedCount", {
    checked,
    total: items.length,
  });
}
