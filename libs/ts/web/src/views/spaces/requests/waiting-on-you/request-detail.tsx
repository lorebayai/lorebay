"use client";

import { personFirstName } from "@lorebay/ui/person-initials";
import { AnswerOptions } from "@lorebay/ui/answer-options";
import { Button } from "@lorebay/ui/button";
import {
  isTextRead,
  readFirstKey,
  TextEnd,
  useTextRead,
} from "@lorebay/ui/read-first";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { DiffView } from "@lorebay/ui/diff-view";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { Link } from "@lorebay/ui/link";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { FactList } from "@lorebay/ui/fact-list";
import { DotValues, isolateValues, LtrValue } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "@lorebay/ui/phone-sheet";
import {
  ProvenanceLine,
  type ProvenanceSegment,
} from "@lorebay/ui/provenance-line";
import { RequestChip } from "@lorebay/ui/request-chip";
import { AmountFigure } from "@lorebay/ui/stat-figure";
import { StateChip } from "@lorebay/ui/state-chip";
import { useFormats } from "@lorebay/ui/format";
import {
  FileText,
  ChevronDown,
  ChevronUp,
  CircleCheck,
  Ellipsis,
} from "lucide-react";
import { ApprovalBlock } from "../approval-block";
import { RequestAsker, RequestCardHead } from "./request-card-head";
import { RequestEnd, RequestEndMenu } from "./request-end";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import { useDraftMoveHold } from "../../../../shell/hold-move";
import { useForgetOnLeave, useKeptDraft } from "../../../../shell/kept-draft";
import {
  allowedRouteHref,
  followRouteLink,
  routeIsVisible,
  viewStateKey,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import { needsStepUp, requestHref, shownTarget } from "../request";
import { requestTargetHref } from "../request-target";
import type { RequestReviewDecisions } from "./request-review";
import { RequestPane, RequestRef, OutcomeLine } from "@lorebay/ui/request-pane";
import { UnsentWords } from "@lorebay/ui/unsent-words";
import {
  useContext,
  useEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { createPortal } from "react-dom";
import type { ProposalNotMeControl } from "../../../../api/proposal-decision";
import { ProposalDecisionReceipt } from "../proposal-decision-receipt";

import { useTranslations } from "#translator";
import {
  actInText,
  ChangeToDecide,
} from "../../knowledge/review/change-to-decide";
import { OwnAgentApprovalView } from "../own-agent-approval/own-agent-approval-view";
import { ChangeActions, KnowledgeReview } from "./knowledge-review";
import { emptyReason } from "./decision-reason";
import { DeclineRemaining } from "./decline-remaining";
import { markedRevision, textChange } from "./marked-difference";
import {
  DecisionActions,
  DecisionEvidence,
  confirmBlocked,
  hasDecisionActions,
  receiptVerbKey,
} from "./decision-view";
import type {
  ClosedQuestion,
  Decide,
  HeldPick,
  Outcome,
  Receipt,
  Request,
  Settled,
} from "../request";
import {
  SelectedReview,
  type DeclineReasons,
  type KnowledgeDeclineDrafts,
  type KnowledgeReviewActions,
} from "./review-evidence";
import { knowledgeChangeReadKey, requestReadKey } from "../read-first-keys";
import { useHeldRequest } from "../use-held";
import css from "./request-detail.module.css";

const noReasons: Readonly<
  Record<string, DeclineReasons["entries"][number] & { requestId: string }>
> = {};

const currencies = new Set<string>(Intl.supportedValuesOf("currency"));
const currencyAmount =
  /^([A-Z]{3}|[A-Z]{0,3}\p{Sc})?\s*([+\u2212-]?\s*\p{Nd}+(?:[.,'’\u00a0\u202f \u066b\u066c]\p{Nd}+)*)\s*([A-Z]{3}|[A-Z]{0,3}\p{Sc})?$/u;

function isCurrencyAmount(value: string): boolean {
  const match = currencyAmount.exec(
    value
      .trim()
      .replace(
        /^[+\u2212-](?=\s*(\p{Sc}|[A-Z]{3}\s))/u,
        (sign, currency: string) =>
          currencies.has(currency.trim()) || /\p{Sc}/u.test(currency)
            ? ""
            : sign,
      ),
  );
  const before = match?.[1];
  const after = match?.[3];
  const currency = before ?? after;
  return Boolean(
    currency &&
    !(before && after) &&
    (/\p{Sc}$/u.test(currency) || currencies.has(currency)),
  );
}

export function RequestDetail({
  request: latestRequest,
  shortcuts,
  answerScope,
  actor,
  space,
  provenance,
  outcome,
  receipt,
  onDecision,
  isDecisionAllowed,
  actionsSuspended,
  writesClosed,
  editorKeys,
  navigation,
  changesDecisions,
  knowledgeReview,
  proposalNotMe,
  approveLabel,
  approveAccessibleName,
  approveBlocked,
  held,
  onUndo,
  viewed,
  onView,
  settled,
  phone,
  offline,
  initialDecisionForm,
  initialKnowledgeDecline,
  initialWriteAnswer,
  written,
  onWrite,
  declineReasons,
  answerSent,
  answerMayHaveArrived,
  sending,
  notice,
  management,
  actionOverride,
  error,
  back,
  afterActions,
  recovery,
  details,
  readOnlyHint,
  cardPosition,
  onNextWaiting,
  hasNextWaiting,
  nextWaitingTitle,
  nextWaitingLabel,
  phoneMoreTarget,
  inSplit = false,
  restLabel,
  pageHeading,
  closed,
}: {
  request: Request;
  shortcuts: boolean;
  answerScope?: RefObject<HTMLElement | null>;
  actor: KindActor;
  space?: { href: string; label: string };
  provenance: readonly ProvenanceSegment[];
  outcome?: Outcome;
  /** Set once the request is resolved; it takes the place of the actions. */
  receipt?: Receipt;
  onDecision: (...details: Parameters<Decide>) => void;
  isDecisionAllowed: (verb: string) => boolean;
  actionsSuspended?: boolean;
  writesClosed?: boolean;
  editorKeys?: Readonly<Record<string, string>>;
  navigation: RouteNavigation;
  changesDecisions?: RequestReviewDecisions;
  knowledgeReview?: KnowledgeReviewActions;
  proposalNotMe?: ProposalNotMeControl;
  approveLabel?: string;
  approveAccessibleName?: string;
  approveBlocked?: string;
  held?: HeldPick;
  onUndo?: () => void;
  viewed: readonly string[];
  onView: (changes: readonly string[]) => void;
  settled: Settled;
  phone: boolean;
  offline?: boolean;
  initialDecisionForm?: number;
  initialKnowledgeDecline?: boolean;
  initialWriteAnswer?: boolean;
  /** A half-written answer to start the box with. */
  written?: string;
  onWrite?: (text: string) => void;
  /** A host that keeps decline reasons; without one the detail keeps them while it stays. */
  declineReasons?: DeclineReasons;
  /** Whether a send from this component was accepted. */
  answerSent?: boolean;
  /** Its reply was lost, so the written words can't be called unsent. */
  answerMayHaveArrived?: boolean;
  /** Whether a send for this request is currently in flight. */
  sending?: boolean;
  notice?: Receipt;
  management?: ReactNode;
  actionOverride?: ReactNode;
  error?: string;
  back?: ReactNode;
  afterActions?: ReactNode;
  recovery?: ReactNode;
  details?: ReactNode;
  readOnlyHint?: ReactNode;
  cardPosition?: {
    index: number;
    total: number;
    onPrevious?: () => void;
    onNext?: () => void;
  };
  onNextWaiting?: () => void;
  hasNextWaiting?: boolean;
  nextWaitingTitle?: string;
  nextWaitingLabel?: string;
  phoneMoreTarget?: HTMLElement | null;
  /** Set when shown beside the Inbox list so the group already indicates blocking. */
  inSplit?: boolean;
  /** Label for ReadFirstButton while text remains unread (e.g. "Read the rest" on a full page). */
  restLabel?: string;
  pageHeading?: boolean;
  /** Set once an open question stops accepting answers while on screen. */
  closed?: ClosedQuestion;
}) {
  const [phoneDetailsOpen, setPhoneDetailsOpen] = useState(false);
  const [desktopDetailsOpen, setDesktopDetailsOpen] = useState(false);
  const [headScrolledOut, setHeadScrolledOut] = useState(false);
  const desktopDetailsRef = useRef<HTMLDivElement>(null);
  const detailsReturnFocusRef = useRef<HTMLElement | null>(null);
  const paneBodyRef = useRef<HTMLDivElement>(null);
  const cardHeadRef = useRef<HTMLDivElement>(null);
  const t = useTranslations();
  const fmt = useFormats();
  const { request, revised } = useHeldRequest(latestRequest);
  const Heading = pageHeading ? "h1" : "h2";
  const ownAnswer = {
    id: "own",
    label: t("web.requests.inlineDecision.writeOwnAnswer"),
    own: true as const,
  };
  const currentReceipt = notice ?? receipt;
  const decisionRecorded = Boolean((receipt || outcome) && !held);
  const base = useContext(FrameWebBase);
  const stepUp = needsStepUp(request);
  const proposal =
    request.kind === "Review" && request.target.section === "knowledge";
  const waiting = !currentReceipt && !outcome;
  const notMeControl =
    writesClosed || actionsSuspended || offline ? undefined : proposalNotMe;
  const canAct = waiting && !actionOverride && !actionsSuspended;
  const trailHref = allowedRouteHref(
    base,
    navigation,
    receipt?.trail?.href,
    undefined,
    { spaceId: request.target.spaceId || undefined },
  );
  const [openChange, setOpenChange] = useState(request.changes?.[0]?.id ?? "");
  const [declining, setDeclining] = useState(
    initialKnowledgeDecline ? (request.changes?.[0]?.id ?? "") : "",
  );
  if (actionOverride && declining) setDeclining("");
  // Held here because the box leaves the page while the answer is being sent.
  const keptAs = request.recordId ?? request.id;
  const [draft, setDraft, restored] = useKeptDraft(
    keptAs,
    "answer",
    written ?? "",
  );
  const [declineDraft, setDeclineDraft] = useKeptDraft(
    keptAs,
    "decline",
    emptyReason,
  );
  const [ownReasons, setOwnReasons] = useKeptDraft(
    keptAs,
    "reasons",
    noReasons,
  );
  // A withdrawn or stale request keeps its draft hold until the unsent words are gone.
  const hasUnsentClosedWords = Boolean(
    (closed ||
      outcome?.byReader === false ||
      outcome?.verb === "Withdrawn" ||
      outcome?.verb === "Out of date") &&
    (draft.trim() || declineDraft.text.trim()),
  );
  useForgetOnLeave(
    (outcome || notice || closed) && !held && !hasUnsentClosedWords
      ? [keptAs]
      : [],
  );
  const drop = (key: string) => (c: typeof ownReasons) =>
    Object.fromEntries(Object.entries(c).filter(([k]) => k !== key));
  const reasons: DeclineReasons = declineReasons ?? {
    entries: Object.values(ownReasons).filter(
      (entry) => entry.requestId === request.id,
    ),
    set: (proposalId, value, title) => {
      setOwnReasons(
        value.text || value.selectedId
          ? (c) => ({
              ...c,
              [proposalId]: {
                requestId: request.id,
                proposalId,
                title,
                value,
              },
            })
          : drop(proposalId),
      );
    },
    clear: (proposalId) => {
      setOwnReasons(drop(proposalId));
    },
  };
  // A host's reason follows a revised proposal; the detail's own stays with the one it was typed on.
  const reasonId = (id: string, hash: string) =>
    declineReasons ? id : viewStateKey(request.id, id, hash);
  const declineDrafts: KnowledgeDeclineDrafts = {
    get: (id, hash) =>
      reasons.entries.find((entry) => entry.proposalId === reasonId(id, hash))
        ?.value ?? emptyReason,
    set: (id, hash, value, title) => {
      reasons.set(reasonId(id, hash), value, title);
    },
    clear: (id, hash) => {
      reasons.clear(reasonId(id, hash));
    },
    keeps: Boolean(declineReasons),
    pending: (id) =>
      reasons.entries.some((entry) => entry.proposalId === id && entry.pending),
  };
  const listedReasons = new Set(
    request.review?.kind === "knowledge" &&
      !request.reviewError &&
      !outcome?.knowledgeDecisions
      ? request.review.proposals.map((item) =>
          reasonId(item.id, item.change.hash),
        )
      : [],
  );
  const goneReasons = reasons.entries.filter(
    (entry) =>
      !entry.pending &&
      entry.value.text.trim() &&
      !listedReasons.has(entry.proposalId),
  );
  // Clear only once a send from this component was accepted.
  if (draft && answerSent) setDraft("");
  const keptAnswer = Boolean(
    draft.trim() &&
    !answerSent &&
    !answerMayHaveArrived &&
    !sending &&
    !stepUp &&
    request.kind === "Question" &&
    !request.optionOnly &&
    !held &&
    (writesClosed || !waiting || !isDecisionAllowed("Answered")),
  );
  const approval = request.kind === "Approval" && !stepUp;
  const recovered = recovery && <div className={css.recovery}>{recovery}</div>;
  const keptDecline = Boolean(
    approval &&
    declineDraft.text.trim() &&
    !recovery &&
    (writesClosed || !isDecisionAllowed("Declined")),
  );
  const hasDraft =
    draft !== "" &&
    !stepUp &&
    request.kind === "Question" &&
    (waiting || Boolean(held)) &&
    (Boolean(held) || isDecisionAllowed("Answered"));
  const keepingDraft =
    hasDraft ||
    keptAnswer ||
    reasons.entries.some((entry) => entry.value.text.trim()) ||
    (approval && Boolean(declineDraft.text.trim()));
  useDraftMoveHold(keepingDraft);
  const blocked =
    waiting && !actionOverride && confirmBlocked(request, navigation, base);
  const changes = request.changes;
  const readKey = requestReadKey(request);
  const changeKeys = changes
    ? Object.fromEntries(
        changes.map((change) => [
          change.id,
          knowledgeChangeReadKey(request.recordId ?? request.id, change),
        ]),
      )
    : undefined;
  const plainApproval =
    request.kind === "Approval" &&
    !request.goalAction &&
    !request.review &&
    !request.reviewError &&
    !request.changes &&
    !request.removedKnowledge?.length &&
    !request.ownAgentApproval;
  const isQuestionCard =
    request.kind === "Question" && !stepUp && !currentReceipt;
  const isCard =
    !currentReceipt &&
    (plainApproval ||
      isQuestionCard ||
      (!stepUp && Boolean(request.goalAction)));
  const isEraseFacts = Boolean(
    request.approval &&
    request.target.section === "knowledge" &&
    request.approval.values.length > 1 &&
    request.approval.values.every(
      (row) => row.name === request.approval?.values[0]?.name,
    ),
  );
  const approvalValues = request.approval?.values ?? [];
  const moneyValues = approvalValues.filter(({ value }) =>
    isCurrencyAmount(value),
  );
  const leadAmount = moneyValues.length === 1 ? moneyValues[0] : undefined;
  const remainingApprovalValues = approvalValues.filter(
    (entry) => entry !== leadAmount,
  );
  const approvalFile = request.approval?.file;
  const limit = request.approval?.gateWording;
  const usesApprovalBlock = plainApproval && !isEraseFacts;
  const inlineApprovalValues = remainingApprovalValues.filter(({ value }) =>
    isCurrencyAmount(value),
  );
  const foldedApprovalValues = remainingApprovalValues.filter(
    ({ value }) => !isCurrencyAmount(value),
  );
  const foldApprovalValues =
    phone &&
    isCard &&
    usesApprovalBlock &&
    !request.serverActed &&
    !request.serverWorded &&
    !request.agentJoin &&
    foldedApprovalValues.length > 2;
  const foldedReadKey = readFirstKey(readKey, "folded");
  const needsReadEnd =
    !changes &&
    waiting &&
    canAct &&
    !stepUp &&
    request.kind !== "Question" &&
    !request.reviewError &&
    (request.kind !== "Review" || Boolean(request.review)) &&
    hasDecisionActions({
      t,
      request,
      navigation,
      isDecisionAllowed,
      presentation: proposal ? "proposal" : undefined,
      base,
    });
  const mainBodyRead =
    useTextRead(foldApprovalValues && needsReadEnd ? readKey : undefined) ===
    true;
  const foldedDetailsRead =
    useTextRead(
      foldApprovalValues && needsReadEnd ? foldedReadKey : undefined,
    ) === true;
  const isTrueAnswer = outcome?.verb === "Answered";
  const advance = onNextWaiting;
  const nextLabel =
    nextWaitingLabel ??
    t(
      hasNextWaiting === false
        ? "web.requests.requestDetail.backToInbox"
        : "web.requests.requestDetail.nextRequest",
    );
  const showNextButton = Boolean(advance);
  function dismissQuestion() {
    if (actionsSuspended) return;
    onDecision("Dismissed", request.question, true);
  }
  const effectiveManagement =
    management ??
    (!receipt &&
    !outcome &&
    !stepUp &&
    !actionsSuspended &&
    request.kind === "Question" &&
    isDecisionAllowed("Dismissed") ? (
      <Menu presentation={phone ? "sheet" : "popover"}>
        <MenuTrigger
          render={
            <IconButton
              data-request-menu={request.id}
              data-phone={phone || undefined}
              icon={Ellipsis}
              size="sm"
              label={t("web.requests.requestDetail.moreActions")}
            />
          }
        />
        <MenuContent
          align="end"
          aria-label={t("web.requests.requestDetail.moreActions")}
        >
          <MenuItem value="dismiss" onSelect={dismissQuestion}>
            {t("web.requests.requestDetail.dismissQuestion")}
          </MenuItem>
        </MenuContent>
      </Menu>
    ) : undefined);
  const shortAsker = personFirstName(request.asker || actor.name) || actor.name;
  const approvalAsker = request.askerLabel ?? request.asker;
  const isolatedApprovalAsker = `\u2068${approvalAsker}\u2069`;
  const hasPinnedQuestion = !closed && isCard && !isQuestionCard;
  useEffect(() => {
    const body = paneBodyRef.current;
    const head = cardHeadRef.current;
    if (!hasPinnedQuestion || !body || !head) {
      setHeadScrolledOut(false);
      return;
    }
    const update = () => {
      const h2 = head.querySelector<HTMLElement>(
        ":is(h1, h2)[data-pane-heading]",
      );
      if (!h2) return;
      const bodyTop = body.getBoundingClientRect().top;
      const h2Bottom = h2.getBoundingClientRect().bottom;
      setHeadScrolledOut((current) =>
        current ? h2Bottom < bodyTop + 48 : h2Bottom <= bodyTop + 4,
      );
    };
    update();
    body.addEventListener("scroll", update, { passive: true });
    return () => {
      body.removeEventListener("scroll", update);
    };
  }, [hasPinnedQuestion, request.id]);
  const normalizeTitle = (value: string) => value.trim().replace(/\.$/u, "");
  const resultMatchesQuestion =
    Boolean(request.result) &&
    normalizeTitle(request.result?.name ?? "") ===
      normalizeTitle(request.question);
  const showApprovalConsequence =
    waiting &&
    !actionOverride &&
    !readOnlyHint &&
    isDecisionAllowed("Approved") &&
    plainApproval &&
    !request.agentJoin &&
    !request.serverActed &&
    moneyValues.length > 0;
  const evidence = useRef<HTMLDivElement>(null);
  const isEndable = request.kind === "Question" || plainApproval;
  const endReason =
    closed?.reason ??
    (isEndable && !held && !receipt?.action
      ? outcome?.verb === "Withdrawn"
        ? "withdrawn"
        : outcome?.verb === "Out of date"
          ? "stale"
          : outcome?.byReader === false &&
              ["Answered", "Approved", "Declined", "Dismissed"].includes(
                outcome.verb,
              )
            ? "decided"
            : undefined
      : undefined);
  const outcomeTitle =
    outcome?.verb === "Approved"
      ? "approved"
      : outcome?.verb === "Declined"
        ? "declined"
        : outcome?.verb === "Answered"
          ? "answered"
          : outcome?.verb === "Dismissed"
            ? "dismissed"
            : undefined;
  const ownOutcome =
    isEndable &&
    outcomeTitle &&
    !held &&
    !notice &&
    !receipt?.action &&
    !endReason;
  const waitingForPickup =
    actor.type === "agent" &&
    !request.serverActed &&
    !request.ownAgentApproval &&
    !outcome?.pickedUp &&
    !receipt?.trail?.pickedUp &&
    outcome?.verb !== "Dismissed";
  const pickupLine = waitingForPickup && (
    <p className={css.subdued} dir="auto">
      {t("web.requests.requestDetail.hearsAtNextCall", { asker: shortAsker })}
    </p>
  );
  const singleLineAttribution = plainApproval || isQuestionCard;
  const askerSubline =
    !singleLineAttribution && space
      ? request.blocking && !inSplit && !receipt && !outcome && !closed
        ? t("web.requests.requestDetail.blocksSuffix", { space: space.label })
        : space.label
      : undefined;
  const asksLine = singleLineAttribution
    ? space
      ? t.rich("web.requests.requestDetail.asksInSpace", {
          name: isolatedApprovalAsker,
          space: space.label,
          place: (chunks) => <bdi className={css.askerSpace}>{chunks}</bdi>,
        })
      : t("web.requests.requestDetail.asks", { name: isolatedApprovalAsker })
    : request.goalAction === "confirm"
      ? t(
          outcome || closed
            ? "web.requests.requestDetail.saidGoalReached"
            : "web.requests.requestDetail.saysGoalReached",
          { name: shortAsker },
        )
      : request.kind === "Approval" && !request.goalAction
        ? t(
            readOnlyHint
              ? outcome || closed
                ? "web.requests.requestDetail.askedApprovalReadOnly"
                : "web.requests.requestDetail.asksApprovalReadOnly"
              : outcome || closed
                ? "web.requests.requestDetail.askedApproval"
                : "web.requests.requestDetail.asksApproval",
            { name: isolatedApprovalAsker },
          )
        : t(
            outcome || closed
              ? "web.requests.requestDetail.asked"
              : "web.requests.requestDetail.asks",
            { name: shortAsker },
          );
  const nextButton = showNextButton ? (
    <Button
      variant="primary"
      size="touch"
      className={css.nextButton}
      onClick={advance}
    >
      {nextLabel}
    </Button>
  ) : null;
  const file = approvalFile && (
    <div className={css.approvalFile}>
      <Icon icon={FileText} size="sm" />
      <div className={css.approvalFileText}>
        <span className={css.approvalFileName} dir="auto">
          <bdi>{approvalFile.name}</bdi>
        </span>
        {approvalFile.sizeBytes !== undefined && (
          <span className={css.subdued}>
            {fmt.size(approvalFile.sizeBytes)}
          </span>
        )}
      </div>
      {approvalFile.downloadHref && (
        <Link variant="place" href={approvalFile.downloadHref}>
          {t("web.requests.requestDetail.downloadFile")}
        </Link>
      )}
    </div>
  );
  if (endReason || ownOutcome) {
    const noAccess = endReason === "no-access";
    const unsentText = draft.trim()
      ? draft
      : declineDraft.text.trim()
        ? declineDraft.text
        : "";
    const form = request.kind === "Approval" ? "approval" : "question";
    const name =
      endReason === "withdrawn"
        ? (closed?.asker ?? request.asker)
        : outcome?.actor;
    const endVerb = outcomeTitle ?? "answered";
    const title =
      endReason === "withdrawn"
        ? name
          ? t.rich("web.requests.requestDetail.tookBackRequest", {
              name,
              who: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t("web.requests.requestDetail.linkedWithdrawn")
        : endReason === "decided" && name
          ? t.rich("web.requests.requestDetail.decidedElsewhere", {
              name,
              verb: endVerb,
              form,
              who: (chunks) => <bdi>{chunks}</bdi>,
            })
          : endReason
            ? t(
                noAccess
                  ? "web.requests.requestDetail.closedNoAccess"
                  : endReason === "stale"
                    ? "web.requests.requestDetail.closedStale"
                    : "web.requests.requestDetail.closedDecided",
                { form, hasDraft: "no" },
              )
            : t("web.requests.requestDetail.outcomeTitle", { verb: endVerb });
    const when = outcome?.when || receipt?.when || notice?.when;
    const target = shownTarget(request.target);
    const targetHref = target && requestTargetHref(base, navigation, target);
    const spaceHref =
      request.target.spaceOnly &&
      allowedRouteHref(base, navigation, space?.href, "space", {
        spaceId: request.target.spaceId,
      });
    const reference =
      target && targetHref
        ? { href: targetHref, label: target.title }
        : space && spaceHref
          ? { href: spaceHref, label: space.label }
          : undefined;
    const referenceMenu =
      phoneMoreTarget &&
      !noAccess &&
      reference &&
      createPortal(
        <RequestEndMenu>
          <MenuItem
            value={reference.href}
            render={
              <Link
                href={reference.href}
                onClick={(event) => {
                  followRouteLink(event, reference.href, navigation.onNavigate);
                }}
              />
            }
          >
            <bdi>{reference.label}</bdi>
          </MenuItem>
        </RequestEndMenu>,
        phoneMoreTarget,
      );
    const answer =
      outcome?.answer &&
      (endVerb === "answered" ||
        (endVerb === "declined" &&
          !outcome.message &&
          outcome.answer !== request.question) ||
        outcome.byReader === false)
        ? outcome.answer
        : undefined;
    const consequence =
      outcome?.message ??
      (ownOutcome
        ? t("web.requests.requestDetail.outcomeEffect", { verb: endVerb })
        : undefined);
    const nextHint = endReason && nextWaitingTitle && (
      <p className={css.subdued} dir="auto">
        {t.rich("web.requests.requestDetail.nextWaitingTitle", {
          title: nextWaitingTitle,
          name: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
    );
    return (
      <RequestEnd
        title={title}
        pageHeading={pageHeading}
        phone={phone}
        attribution={
          ownOutcome && (
            <RequestAsker
              actor={actor}
              shortAsker={shortAsker}
              asksLine={t("web.requests.requestDetail.asked", {
                name: isolatedApprovalAsker,
              })}
            />
          )
        }
        closed={Boolean(endReason)}
        action={nextButton}
        keepActionVisible={Boolean(unsentText)}
        hint={nextHint}
      >
        {referenceMenu}
        {!noAccess && (
          <>
            {request.question && (
              <p className={css.subdued}>
                <bdi>{request.question}</bdi>
              </p>
            )}
            {endReason ? (
              <>
                {when && <LtrValue className={css.subdued}>{when}</LtrValue>}
                {answer && <bdi>{answer}</bdi>}
                {(consequence || outcome?.channel) &&
                  (consequence || outcome?.channel) !== answer && (
                    <p className={css.subdued} dir="auto">
                      {consequence || outcome?.channel}
                    </p>
                  )}
              </>
            ) : (
              <>
                <div className={css.endFacts}>
                  <bdi>{consequence}</bdi>
                  {when && <LtrValue className={css.subdued}>{when}</LtrValue>}
                </div>
                {answer && answer !== consequence && <bdi>{answer}</bdi>}
                {pickupLine}
              </>
            )}
            {targetHref && !referenceMenu && (
              <Link
                variant="place"
                href={targetHref}
                onClick={(event) => {
                  followRouteLink(event, targetHref, navigation.onNavigate);
                }}
              >
                <bdi>{target.title}</bdi>
              </Link>
            )}
            {file}
          </>
        )}
        {endReason && (
          <UnsentWords
            words={unsentText}
            phone={phone}
            scrollable
            copyInHeading
          />
        )}
      </RequestEnd>
    );
  }
  const resolved = currentReceipt ? (
    <div className={css.answeredStack}>
      <OutcomeLine
        words={currentReceipt.words}
        detail={currentReceipt.detail}
        action={answerMayHaveArrived ? undefined : currentReceipt.action}
      />
      {!closed && !notice && pickupLine}
      {!notice && nextButton}
    </div>
  ) : isTrueAnswer && phone && request.kind === "Question" ? (
    nextButton || (held && onUndo) ? (
      <div
        className={css.phoneAnsweredFoot}
        data-request-held={held ? "" : undefined}
        data-phone-answered-foot=""
      >
        {nextButton}
        {held && onUndo && (
          <Button
            variant="ghost"
            size="touch"
            className={css.phoneUndo}
            disabled={answerMayHaveArrived}
            onClick={onUndo}
          >
            {t("web.requests.inlineDecision.undo")}
          </Button>
        )}
      </div>
    ) : (
      false
    )
  ) : outcome && held && onUndo && isTrueAnswer ? (
    <div className={css.answeredStack}>
      <div className={css.answeredBand} data-request-held="">
        <span className={css.answeredCheck} aria-hidden="true">
          <Icon icon={CircleCheck} size="sm" />
        </span>
        <span className={css.answeredWords} role="status">
          <strong>{outcome.answer}</strong>
          <span>{t("web.requests.requestDetail.youAnswered")}</span>
        </span>
        <Button
          variant="ghost"
          size="sm"
          className={css.answeredUndo}
          disabled={answerMayHaveArrived}
          onClick={onUndo}
        >
          {t("web.requests.inlineDecision.undo")}
        </Button>
      </div>
      {nextButton}
    </div>
  ) : outcome ? (
    <div className={css.answeredStack}>
      <OutcomeLine
        tone="success"
        words={
          outcome.closingKnowledgeDecision ??
          outcome.rich ??
          outcome.message ??
          t.rich("web.requests.decisionView.receiptLine", {
            verb: receiptVerbKey(outcome.verb),
            fallback: outcome.verb,
            hasAnswer:
              outcome.verb !== "Dismissed" && outcome.answer ? "yes" : "no",
            answer: outcome.answer,
            v: (chunks) => <bdi>{chunks}</bdi>,
          })
        }
        action={
          !answerMayHaveArrived && onUndo
            ? {
                label: t("web.requests.inlineDecision.undo"),
                run: onUndo,
              }
            : undefined
        }
      />
      {!held && !closed && pickupLine}
      {nextButton}
    </div>
  ) : undefined;
  if (request.ownAgentApproval && !closed)
    return (
      <OwnAgentApprovalView
        approval={request.ownAgentApproval}
        presentation="inbox"
        details={details}
        phone={phone}
        resolution={
          resolved ??
          (stepUp ? (
            <DecisionActions
              request={request}
              phone={phone}
              navigation={navigation}
              decide={onDecision}
              isDecisionAllowed={isDecisionAllowed}
            />
          ) : undefined)
        }
        approveLabel={approveLabel}
        contextLabel={space?.label}
        approveAccessibleName={approveAccessibleName}
        approveBlocked={approveBlocked}
        error={error}
        back={back}
        afterActions={
          <>
            {recovered}
            {afterActions}
          </>
        }
        onApprove={
          canAct && !stepUp && isDecisionAllowed("Approved")
            ? () => {
                onDecision("Approved", request.question);
              }
            : undefined
        }
        onDecline={
          canAct && !stepUp && isDecisionAllowed("Declined")
            ? (reason) => {
                onDecision("Declined", request.question, false, { reason });
              }
            : undefined
        }
      />
    );
  function nextChange() {
    const next =
      changes?.find(
        ({ id }) => !settled[id] && !isTextRead(changeKeys?.[id]),
      ) ?? changes?.find(({ id }) => !settled[id] && !viewed.includes(id));
    if (!next) return;
    setOpenChange(next.id);
    requestAnimationFrame(() => {
      const active = evidence.current?.querySelector(
        "button[aria-expanded=true]",
      );
      active?.scrollIntoView({ block: "nearest" });
    });
  }
  function focusChange() {
    evidence.current
      ?.querySelector<HTMLElement>("button[aria-expanded=true]")
      ?.focus();
  }

  const actions =
    actionOverride ??
    (keptAnswer || keptDecline ? undefined : resolved) ??
    (!stepUp && request.kind === "Question" ? (
      (keptAnswer ||
        isDecisionAllowed("Answered") ||
        isDecisionAllowed("Dismissed")) && (
        <div className={css.questionActions}>
          {(keptAnswer || isDecisionAllowed("Answered")) && (
            <AnswerOptions
              key={`${editorKeys?.Answered ?? request.id}:${String(restored)}`}
              options={
                request.optionOnly
                  ? [...(request.options ?? [])]
                  : [...(request.options ?? []), ownAnswer]
              }
              asker={{
                name: shortAsker,
                bareName: shortAsker,
                tint: actor.tint,
                harness: actor.harness,
              }}
              disabled={actionsSuspended}
              shortcuts={shortcuts}
              phoneSummary={
                phone &&
                !outcome &&
                !currentReceipt &&
                !draft &&
                !initialWriteAnswer
              }
              sheetTitle={request.question}
              canSendWrittenAnswer={
                !writesClosed && !request.optionOnly && !offline
              }
              scopeRef={answerScope}
              variant="stacked"
              layout={phone ? "phone" : undefined}
              labels={{
                ownAnswerSubmit: t(
                  offline
                    ? "web.requests.requestDetail.reconnectToSend"
                    : "web.requests.inlineDecision.sendAnswer",
                ),
              }}
              draft={request.optionOnly ? undefined : draft}
              onDraftChange={
                request.optionOnly
                  ? undefined
                  : (text) => {
                      setDraft(text);
                      onWrite?.(text);
                    }
              }
              keepOpenOnPick
              initialState={
                !request.optionOnly && (draft || initialWriteAnswer)
                  ? { kind: "editor", option: ownAnswer }
                  : undefined
              }
              onPick={({ option, text, keyboard }) => {
                if (actionsSuspended) return;
                onDecision(
                  "Answered",
                  text ?? option.label,
                  !keyboard && text === undefined,
                  text === undefined
                    ? { pickedOptionId: option.id }
                    : undefined,
                );
              }}
            />
          )}
        </div>
      )
    ) : !stepUp &&
      (declining || request.review?.kind === "knowledge") ? null : !stepUp &&
      changes ? (
      <ChangeActions
        changes={changes}
        viewed={viewed}
        settled={settled}
        textKeys={changeKeys}
        openKey={changeKeys?.[openChange]}
        nextChange={nextChange}
        onReviewReady={focusChange}
        approveRemaining={
          canAct ? changesDecisions?.approveRemaining : undefined
        }
      />
    ) : (
      !request.reviewError &&
      (keptDecline ||
        hasDecisionActions({
          t,
          request,
          navigation,
          isDecisionAllowed,
          presentation: proposal ? "proposal" : undefined,
          base,
        })) && (
        <div inert={actionsSuspended && !keptDecline}>
          <DecisionActions
            request={request}
            textKey={readKey}
            needsRest={
              foldApprovalValues &&
              needsReadEnd &&
              mainBodyRead &&
              !foldedDetailsRead
            }
            onShowRest={
              foldApprovalValues && mainBodyRead
                ? (opener) => {
                    detailsReturnFocusRef.current = opener;
                    setPhoneDetailsOpen(true);
                  }
                : undefined
            }
            restLabel={restLabel}
            phone={phone}
            initialForm={initialDecisionForm}
            decide={(verb, answer, pointer, details) => {
              if (actionsSuspended) return;
              const decline = approval && verb === "Declined";
              onDecision(
                verb,
                plainApproval && decline ? (details?.reason ?? "") : answer,
                pointer,
                decline
                  ? {
                      ...details,
                      onRecorded: () => {
                        setDeclineDraft(emptyReason);
                        details?.onRecorded?.();
                      },
                    }
                  : details,
              );
            }}
            navigation={navigation}
            isDecisionAllowed={isDecisionAllowed}
            editorKeys={editorKeys}
            declineDraft={
              approval
                ? {
                    value: declineDraft,
                    onValueChange: setDeclineDraft,
                    focus: !keptDecline,
                  }
                : undefined
            }
            keepDecline={keptDecline}
            presentation={proposal ? "proposal" : isCard ? "card" : undefined}
            stacked={phone}
          />
        </div>
      )
    ));
  const declineRemaining = !actionOverride &&
    request.review?.kind === "knowledge" && (
      <DeclineRemaining
        key={keptAs}
        keptAs={keptAs}
        proposals={request.review.proposals}
        latest={
          latestRequest.review?.kind === "knowledge"
            ? latestRequest.review.proposals
            : []
        }
        knowledge={canAct ? knowledgeReview : undefined}
        settled={settled}
        revised={revised}
        phone={phone}
      />
    );
  // An Approval's action is approved as written, so a long value in it wraps.
  const wrapValues = Boolean(request.approval);
  const showOfferNote = Boolean(
    isQuestionCard &&
    !closed &&
    !(phone && isTrueAnswer) &&
    request.optionOnly &&
    request.why,
  );
  const why = request.why && (
    <p className={showOfferNote ? css.offerNote : css.subdued} dir="auto">
      {isolateValues(request.why)}
    </p>
  );
  const secondaryDetails = (
    <div className={css.detailsBody}>
      <div className={css.metaChips}>
        <RequestChip
          kind={request.kind}
          blocking={!receipt && (!outcome || !!onUndo) && request.blocking}
        />
        {request.taskFinished && (
          <StateChip tone="neutral">{t("web.requests.taskFinished")}</StateChip>
        )}
      </div>
      <RequestReference
        request={request}
        space={space}
        navigation={navigation}
        showKey={!plainApproval || request.target.section !== "goals"}
      />
      <ProvenanceLine segments={provenance} />
      <p className={css.subdued}>
        <LtrValue>{currentReceipt?.when ?? request.age}</LtrValue>
        {request.note && ` · ${request.note}`}
      </p>
      {!showOfferNote && why}
      {isQuestionCard && !receipt && request.ifNoAnswer && (
        <p className={css.subdued} dir="auto">
          {request.ifNoAnswerBy
            ? t.rich("web.requests.requestDetail.ifNoAnswerBy", {
                when: request.ifNoAnswerBy,
                v: () => <bdi>{isolateValues(request.ifNoAnswer ?? "")}</bdi>,
              })
            : t.rich("web.requests.requestDetail.ifNoAnswer", {
                v: () => <bdi>{isolateValues(request.ifNoAnswer ?? "")}</bdi>,
              })}
        </p>
      )}
      {!receipt && request.meanwhile && (
        <p className={css.subdued} dir="auto">
          {t.rich("web.requests.requestDetail.meanwhile", {
            quote: (chunks) => <bdi>{chunks}</bdi>,
            v: () => <bdi>{isolateValues(request.meanwhile ?? "")}</bdi>,
          })}
        </p>
      )}
    </div>
  );
  // A phone shows one group of answers, so the sign-in step joins the change's own.
  const joined =
    phone &&
    stepUp &&
    canAct &&
    request.review?.kind === "knowledge" &&
    request.review.proposals.length === 1 &&
    request.review.proposals.every(({ id }) => knowledgeReview?.decline(id));
  const shownActions = joined ? undefined : keptAnswer && !actionOverride ? (
    <div className={css.questionActions}>
      {resolved}
      <UnsentWords words={draft} phone={phone} />
    </div>
  ) : (
    actions
  );
  const inlineDesktopQuestionActions = isQuestionCard && !phone;
  const detailsInBody = plainApproval || isQuestionCard;
  const phoneDetailsTrigger = phone &&
    isCard &&
    !(isQuestionCard && isTrueAnswer) && (
      <div className={css.phoneDetailsRow}>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className={css.detailsPhoneButton}
          trailingIcon={ChevronDown}
          onClick={(event) => {
            detailsReturnFocusRef.current = event.currentTarget;
            setPhoneDetailsOpen(true);
          }}
        >
          {t("web.requests.requestDetail.seeDetails")}
        </Button>
      </div>
    );
  const detailsDisclosure =
    !phone && isCard && isQuestionCard ? (
      <details className={css.detailsDisclosure}>
        <summary className={css.detailsSummary}>
          <span>{t("web.requests.requestDetail.seeDetails")}</span>
          <Icon icon={ChevronDown} size="sm" />
        </summary>
        {secondaryDetails}
      </details>
    ) : !phone && isCard ? (
      <div className={css.detailsRow}>
        <button
          type="button"
          className={css.detailsSummary}
          aria-expanded={desktopDetailsOpen}
          onClick={() => {
            setDesktopDetailsOpen((open) => {
              const next = !open;
              if (next) {
                requestAnimationFrame(() => {
                  desktopDetailsRef.current?.scrollIntoView({
                    block: "nearest",
                  });
                });
              }
              return next;
            });
          }}
        >
          <span>{t("web.requests.requestDetail.seeDetails")}</span>
          <Icon icon={ChevronDown} size="sm" />
        </button>
      </div>
    ) : null;
  const footer =
    !inlineDesktopQuestionActions &&
    (!declining || actionOverride || currentReceipt || outcome) &&
    ((error && (!phone || !plainApproval)) ||
      blocked ||
      (!isQuestionCard && !plainApproval && detailsDisclosure) ||
      shownActions ||
      (!detailsInBody && phoneDetailsTrigger) ||
      declineRemaining ||
      details ||
      afterActions) ? (
      <>
        {error && (!phone || !plainApproval) && (
          <Notice tone="danger" role="alert">
            {error}
          </Notice>
        )}
        {blocked && (
          <CapabilityLine cause="unsupported" className={css.blocked}>
            {t(
              isReleased("goal_check_forms", navigation.released) &&
                routeIsVisible(navigation, "goal")
                ? "web.requests.stepUp.claimedRecordPass"
                : "web.requests.stepUp.claimedNotHere",
            )}
          </CapabilityLine>
        )}
        {!isQuestionCard && !plainApproval && detailsDisclosure}
        {!detailsInBody && phoneDetailsTrigger}
        {keptDecline && resolved}
        {details && <div className={css.hostDetails}>{details}</div>}
        {shownActions}
        {declineRemaining}
        {afterActions}
      </>
    ) : undefined;
  const topBar =
    !phone &&
    (cardPosition || (!receipt && !outcome && effectiveManagement)) ? (
      <>
        <span className={css.cardPosition}>
          {cardPosition &&
            t("web.requests.requestDetail.position", {
              index: cardPosition.index + 1,
              total: cardPosition.total,
            })}
        </span>
        <span className={css.cardTopActions}>
          {cardPosition && (
            <>
              <IconButton
                icon={ChevronUp}
                label={t("web.requests.requestDetail.previousRequest")}
                size="sm"
                disabled={!cardPosition.onPrevious}
                onClick={cardPosition.onPrevious}
              />
              <IconButton
                icon={ChevronDown}
                label={t("web.requests.requestDetail.nextRequest")}
                size="sm"
                disabled={!cardPosition.onNext}
                onClick={cardPosition.onNext}
              />
            </>
          )}
          {!receipt && !outcome && effectiveManagement}
        </span>
      </>
    ) : undefined;
  return (
    <RequestPane
      topBar={closed ? undefined : topBar}
      pinnedHeader={
        hasPinnedQuestion && headScrolledOut
          ? isolateValues(request.question, "", wrapValues)
          : undefined
      }
      scrollBodyRef={paneBodyRef}
      data-request-resolved={(inSplit && decisionRecorded) || undefined}
      unified={!phone && (isCard || (inSplit && decisionRecorded))}
      className={plainApproval ? css.plainApproval : undefined}
      data-plain-approval={plainApproval || undefined}
      data-question-sheet={singleLineAttribution || undefined}
      wideCard={isCard}
      footer={
        // Keep the batch attempt mounted while the retry notice comes and goes.
        closed || (!recovered && !footer) ? undefined : (
          <>
            {recovered}
            {footer}
          </>
        )
      }
      flow={
        (decisionRecorded && phone) ||
        (!closed &&
          !outcome &&
          !held &&
          !currentReceipt &&
          !actionOverride &&
          !isCard &&
          (request.options?.length ?? 0) >= 3)
      }
    >
      {!closed && back}
      {isQuestionCard && !closed && phone && isTrueAnswer ? null : isCard ? (
        <div
          ref={cardHeadRef}
          className={isQuestionCard ? css.questionCenter : css.cardHead}
          data-card-center={hasPinnedQuestion ? "" : undefined}
          data-phone={phone || undefined}
        >
          <RequestCardHead
            actor={actor}
            shortAsker={shortAsker}
            asksLine={asksLine}
            askerSubline={askerSubline}
            question={request.question}
            wrapValues={wrapValues}
            pageHeading={pageHeading}
            showPhoneMenu={phone && !receipt && !outcome}
            effectiveManagement={effectiveManagement}
            phoneMoreTarget={phoneMoreTarget}
          />
          {plainApproval && phone && error && (
            <Notice tone="danger" role="alert">
              {error}
            </Notice>
          )}
          {request.movedReason && <Notice>{request.movedReason}</Notice>}
          {showOfferNote && why}
          {isQuestionCard && (phoneDetailsTrigger || detailsDisclosure)}
          {inlineDesktopQuestionActions && (
            <div className={css.inlineQuestionActions}>
              {error && (
                <Notice tone="danger" role="alert">
                  {error}
                </Notice>
              )}
              {blocked && (
                <CapabilityLine cause="unsupported" className={css.blocked}>
                  {t(
                    isReleased("goal_check_forms", navigation.released) &&
                      routeIsVisible(navigation, "goal")
                      ? "web.requests.stepUp.claimedRecordPass"
                      : "web.requests.stepUp.claimedNotHere",
                  )}
                </CapabilityLine>
              )}
              {details && <div className={css.hostDetails}>{details}</div>}
              {shownActions}
              {afterActions}
            </div>
          )}
          {phone && (
            <PhoneSheet
              open={phoneDetailsOpen}
              onOpenChange={setPhoneDetailsOpen}
            >
              {foldApprovalValues ? (
                <PhoneSheetContent
                  variant="question"
                  title={t("web.requests.requestDetail.seeDetails")}
                  finalFocus={() => detailsReturnFocusRef.current}
                  detail={
                    <div
                      className={css.phoneDetailsSheet}
                      data-drawer-no-drag=""
                    >
                      <div className={css.foldedDetails}>
                        <ApprovalBlock
                          values={foldedApprovalValues}
                          className={css.amountFacts}
                        />
                        {needsReadEnd && <TextEnd textKey={foldedReadKey} />}
                      </div>
                      {secondaryDetails}
                    </div>
                  }
                >
                  <PhoneSheetAction variant="secondary">
                    {t("web.requests.reasonForm.back")}
                  </PhoneSheetAction>
                </PhoneSheetContent>
              ) : (
                <PhoneSheetContent
                  title={t("web.requests.requestDetail.seeDetails")}
                  finalFocus={() => detailsReturnFocusRef.current}
                >
                  {secondaryDetails}
                </PhoneSheetContent>
              )}
            </PhoneSheet>
          )}
        </div>
      ) : (
        <>
          <div className={css.requestMeta}>
            <span className={css.metaChips}>
              <RequestChip
                kind={request.kind}
                blocking={
                  !receipt && (!outcome || !!onUndo) && request.blocking
                }
              />
              {request.taskFinished && (
                <StateChip tone="neutral">
                  {t("web.requests.taskFinished")}
                </StateChip>
              )}
            </span>
            <span className={css.paneMetaEnd}>
              <LtrValue>{currentReceipt?.when ?? request.age}</LtrValue>
              {!topBar && !receipt && !outcome && effectiveManagement}
            </span>
          </div>
          <RequestReference
            request={request}
            space={space}
            navigation={navigation}
          />
          <ProvenanceLine segments={provenance} />
          <Heading
            data-pane-heading
            tabIndex={-1}
            className={
              request.question.length > 80 ? css.longWords : css.question
            }
            dir="auto"
          >
            <bdi>{isolateValues(request.question, "", wrapValues)}</bdi>
          </Heading>
          {request.movedReason && <Notice>{request.movedReason}</Notice>}
        </>
      )}
      {isQuestionCard && !closed && phone && isTrueAnswer && (
        <div className={css.phoneAnsweredCenter} data-phone-answered-center="">
          <Icon icon={CircleCheck} className={css.phoneAnsweredIcon} />
          <Heading data-pane-heading tabIndex={-1} className={css.question}>
            {t("web.requests.requestDetail.youAnswered")}
          </Heading>
          {outcome.answer && (
            <p className={css.phoneAnsweredChoice} role="status">
              {outcome.answer}
            </p>
          )}
          {!phoneMoreTarget && (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className={css.detailsPhoneButton}
              onClick={() => {
                setPhoneDetailsOpen(true);
              }}
            >
              {t("web.requests.requestDetail.seeDetails")}
            </Button>
          )}
          {phoneMoreTarget &&
            createPortal(
              <Menu presentation="sheet">
                <MenuTrigger
                  render={
                    <IconButton
                      data-request-menu={request.id}
                      data-phone=""
                      icon={Ellipsis}
                      size="sm"
                      label={t("web.requests.requestDetail.moreActions")}
                    />
                  }
                />
                <MenuContent
                  align="end"
                  aria-label={t("web.requests.requestDetail.moreActions")}
                >
                  <MenuItem
                    value="details"
                    onSelect={() => {
                      setPhoneDetailsOpen(true);
                    }}
                  >
                    {t("web.requests.requestDetail.seeDetails")}
                  </MenuItem>
                </MenuContent>
              </Menu>,
              phoneMoreTarget,
            )}
          <PhoneSheet
            open={phoneDetailsOpen}
            onOpenChange={setPhoneDetailsOpen}
          >
            <PhoneSheetContent
              title={t("web.requests.requestDetail.seeDetails")}
            >
              {secondaryDetails}
            </PhoneSheetContent>
          </PhoneSheet>
        </div>
      )}
      {!closed && (
        <>
          {request.heldSpaceDetail && (
            <Notice>{request.heldSpaceDetail}</Notice>
          )}
          {request.takenBackDecisions?.map(({ id, words }) => (
            <Notice key={id}>{words}</Notice>
          ))}
          {outcome?.knowledgeDecisions ? (
            <>
              {why}
              {outcome.message && <strong>{outcome.message}</strong>}
              <ul className={css.knowledgeDecisions} role="list">
                {outcome.knowledgeDecisions.map(
                  ({ id, words, actor, reason, difference, decision }) => {
                    const handled = request.removedKnowledge?.some(
                      (item) => item.id === id,
                    );
                    const { spacing, body } =
                      !handled && difference
                        ? textChange(difference)
                        : { spacing: [], body: undefined };
                    const notes =
                      !handled && difference
                        ? difference
                            .filter((line) => !markedRevision(line).marked)
                            .map((line) => {
                              const text = markedRevision(line).after;
                              return text.startsWith("Summary: ")
                                ? text.slice("Summary: ".length)
                                : text;
                            })
                        : [];
                    return (
                      <li key={id} dir="auto">
                        <span>
                          <DotValues leads values={[words, actor, reason]} />
                        </span>
                        {decision && (
                          <ProposalDecisionReceipt
                            decision={decision}
                            proposalId={id}
                            phone={phone}
                            control={notMeControl}
                          />
                        )}
                        {notes.map((line, index) => (
                          <p key={index} className={css.subdued} dir="auto">
                            {line}
                          </p>
                        ))}
                        {body && (
                          <DiffView
                            path=""
                            title=""
                            entries={request.knowledgeEntries}
                            changes={[{ byline: null, body }]}
                            surface="embedded"
                            context="folded"
                            header="legend"
                            headingLevel={2}
                          />
                        )}
                        {spacing.map((line, index) => (
                          <p key={index} className={css.subdued} dir="auto">
                            {line}
                          </p>
                        ))}
                      </li>
                    );
                  },
                )}
              </ul>
              {!request.review &&
                !request.reviewError &&
                !!request.removedKnowledge?.length && (
                  <RemovedKnowledgeEvidence
                    request={request}
                    navigation={navigation}
                    spaceName={space?.label}
                    showHeading
                  />
                )}
            </>
          ) : request.review || request.reviewError ? (
            <SelectedReview
              request={request}
              headingLevel={pageHeading ? 2 : 3}
              navigation={navigation}
              spaceName={space?.label}
              phone={phone}
              knowledge={
                waiting && !actionOverride ? knowledgeReview : undefined
              }
              knowledgeSuspended={actionsSuspended}
              proposalNotMe={notMeControl}
              revised={revised}
              declineDrafts={declineDrafts}
              handoff={joined && actions}
              headShown
              sheet={{ why: isCard ? undefined : why }}
            />
          ) : request.removedKnowledge?.length ? (
            <RemovedKnowledgeEvidence
              request={request}
              navigation={navigation}
              spaceName={space?.label}
              why={why}
              showHeading={!request.target.objectKey}
            />
          ) : changes ? (
            <>
              {why}
              <div ref={evidence}>
                <KnowledgeReview
                  changes={changes}
                  entries={request.knowledgeEntries}
                  targetTitle={request.target.title}
                  asker={request.askerLabel ?? actor.name}
                  phone={phone}
                  openChange={openChange}
                  setOpenChange={setOpenChange}
                  viewed={viewed}
                  view={(id) => {
                    onView([id]);
                  }}
                  settled={settled}
                  textKeys={changeKeys}
                  approve={changesDecisions?.approve ?? (() => undefined)}
                  decline={changesDecisions?.decline ?? (() => undefined)}
                  declining={declining}
                  setDeclining={setDeclining}
                  locked={!canAct || stepUp || !changesDecisions}
                />
              </div>
            </>
          ) : (
            <DecisionEvidence
              request={request}
              navigation={navigation}
              skipPayment={usesApprovalBlock}
              hideResultName={resultMatchesQuestion}
              settled={decisionRecorded}
              sheet={{ why: isCard ? undefined : why }}
            />
          )}
          {goneReasons.map(({ proposalId, title, value }) => (
            <UnsentWords
              key={proposalId}
              title={title}
              words={value.text}
              phone={phone}
              onDismiss={() => {
                reasons.clear(proposalId);
              }}
            />
          ))}
          {file}
          {leadAmount && (
            <div className={css.leadAmount}>
              <AmountFigure
                value={leadAmount.value}
                purpose={
                  leadAmount.name.trim().toLowerCase() !== "amount" ? (
                    <bdi>{leadAmount.name}</bdi>
                  ) : undefined
                }
              />
            </div>
          )}
          {usesApprovalBlock ? (
            foldApprovalValues ? (
              <ApprovalBlock
                values={inlineApprovalValues}
                className={leadAmount ? css.amountFacts : undefined}
                preview={request.approval?.preview}
              />
            ) : (
              <ApprovalBlock
                values={remainingApprovalValues}
                className={leadAmount ? css.amountFacts : undefined}
                amount={leadAmount ? undefined : request.amount}
                payee={request.payee}
                period={request.approvalPeriod}
                preview={request.approval?.preview}
              />
            )
          ) : (
            request.approval && (
              <>
                {remainingApprovalValues.length > 0 && (
                  <ApprovalFacts
                    values={remainingApprovalValues}
                    compactCounts={isEraseFacts}
                  />
                )}
                {!!request.approval.preview?.length && (
                  <ul>
                    {request.approval.preview.map((line, index) => (
                      <li key={index}>
                        <bdi>{isolateValues(line, "", true)}</bdi>
                      </li>
                    ))}
                  </ul>
                )}
              </>
            )
          )}
          {limit && (
            <p className={css.gateQuote} dir="auto">
              {t.rich("web.requests.requestDetail.youSaidGate", {
                v: () => <bdi>{isolateValues(limit, "", true)}</bdi>,
              })}
            </p>
          )}
          {showApprovalConsequence && (
            <p className={css.consequence} dir="auto">
              {t.rich("web.requests.requestDetail.afterApprovePay", {
                asker: approvalAsker,
                brand: t("brand"),
                who: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </p>
          )}
          {receipt?.trail && (
            <ol
              className={css.answerTrail}
              aria-label={t("web.requests.requestDetail.answerReceipt")}
            >
              <li>
                <strong>{t("web.requests.requestDetail.answered")}</strong>
                <span>{receipt.trail.answered}</span>
              </li>
              {receipt.trail.pickedUp && (
                <li>
                  <strong>{t("web.requests.requestDetail.pickedUp")}</strong>
                  <span>
                    {t.rich("web.requests.requestDetail.pickedUpDetail", {
                      asker: request.askerLabel ?? request.asker,
                      when: receipt.trail.pickedUp,
                      who: (chunks) => <bdi>{chunks}</bdi>,
                    })}
                  </span>
                </li>
              )}
              {receipt.trail.addressed && (
                <li>
                  {trailHref ? (
                    <Link
                      href={trailHref}
                      onClick={(event) => {
                        followRouteLink(
                          event,
                          trailHref,
                          navigation.onNavigate,
                        );
                      }}
                    >
                      {t("web.requests.requestDetail.addressedLink")}
                    </Link>
                  ) : (
                    <strong>{t("web.requests.requestDetail.addressed")}</strong>
                  )}
                  <span>{receipt.trail.addressed}</span>
                </li>
              )}
            </ol>
          )}
          {!receipt && !outcome && !currentReceipt && readOnlyHint && (
            <p className={css.subdued}>{readOnlyHint}</p>
          )}
          {!isQuestionCard && !receipt && request.ifNoAnswer && (
            <p className={css.subdued} dir="auto">
              {request.ifNoAnswerBy
                ? t.rich("web.requests.requestDetail.ifNoAnswerBy", {
                    when: request.ifNoAnswerBy,
                    v: () => (
                      <bdi>{isolateValues(request.ifNoAnswer ?? "")}</bdi>
                    ),
                  })
                : t.rich("web.requests.requestDetail.ifNoAnswer", {
                    v: () => (
                      <bdi>{isolateValues(request.ifNoAnswer ?? "")}</bdi>
                    ),
                  })}
            </p>
          )}
          {!isCard && !receipt && request.meanwhile && (
            <p className={css.subdued} dir="auto">
              {t.rich("web.requests.requestDetail.meanwhile", {
                quote: (chunks) => <bdi>{chunks}</bdi>,
                v: () => <bdi>{isolateValues(request.meanwhile ?? "")}</bdi>,
              })}
            </p>
          )}
          {plainApproval && (phoneDetailsTrigger || detailsDisclosure)}
          {!phone && isCard && !isQuestionCard && desktopDetailsOpen && (
            <div ref={desktopDetailsRef} className={css.expandedCardDetails}>
              {secondaryDetails}
            </div>
          )}
          {waiting && request.alreadyHolds && (
            <Notice>{isolateValues(request.alreadyHolds)}</Notice>
          )}
          {needsReadEnd && <TextEnd textKey={readKey} />}
        </>
      )}
    </RequestPane>
  );
}

function RemovedKnowledgeEvidence({
  request,
  navigation,
  spaceName,
  why,
  showHeading = false,
}: {
  request: Request;
  navigation: RouteNavigation;
  spaceName?: string;
  why?: ReactNode;
  showHeading?: boolean;
}) {
  const t = useTranslations();
  const base = useContext(FrameWebBase);
  const removed = request.removedKnowledge;
  if (!removed?.length) return null;
  return (
    <>
      {removed.map((item, index) => {
        const href = allowedRouteHref(
          base,
          navigation,
          item.href,
          ["knowledge", "request"],
          { spaceId: request.target.spaceId },
        );
        const heading = showHeading && (
          <p className={css.evidence} dir="auto">
            {item.key && (
              <>
                <LtrValue>{item.key}</LtrValue>{" "}
              </>
            )}
            <bdi>{item.title}</bdi>
          </p>
        );
        return (
          <ChangeToDecide
            key={item.id}
            kindLine={
              spaceName ? actInText(t, "removal", spaceName) : undefined
            }
            sheet={{
              heading: heading || undefined,
              why: index === removed.length - 1 ? why : undefined,
            }}
            facts={{
              rule: item.rule ? "stops" : undefined,
              removes: true,
            }}
          >
            {item.body && (
              <DiffView
                path=""
                title=""
                entries={request.knowledgeEntries}
                changes={[
                  { byline: null, body: { before: item.body, after: "" } },
                ]}
                surface="embedded"
                context={item.rule ? "full" : "folded"}
                header="legend"
                headingLevel={2}
              />
            )}
            {href && (
              <p className={css.evidence}>
                <Link
                  href={href}
                  onClick={(event) => {
                    followRouteLink(event, href, navigation.onNavigate);
                  }}
                >
                  {t("web.requests.resolved.viewHistory")}
                </Link>
              </p>
            )}
          </ChangeToDecide>
        );
      })}
    </>
  );
}

function ApprovalFacts({
  values,
  compactCounts,
}: {
  values: readonly { name: string; value: string }[];
  compactCounts: boolean;
}) {
  const sharedLabel =
    compactCounts &&
    values.length > 1 &&
    values.every((row) => row.name === values[0]?.name);
  if (sharedLabel) {
    const counts = values.slice(0, -1);
    const consequence = values.at(-1);
    return (
      <FactList
        variant="sheet"
        facts={[
          {
            id: "erase",
            label: consequence?.name ?? counts[0]?.name ?? "",
            value: (
              <div className={css.eraseSummary}>
                <span className={css.asWritten} dir="auto">
                  <DotValues
                    values={counts.map(({ value }) =>
                      isolateValues(value, "", true),
                    )}
                  />
                </span>
                {consequence && (
                  <span className={css.asWritten} dir="auto">
                    {isolateValues(consequence.value, "", true)}
                  </span>
                )}
              </div>
            ),
          },
        ]}
      />
    );
  }
  return (
    <FactList
      variant="sheet"
      facts={values.map(({ name, value }, index) => ({
        id: String(index),
        label: name,
        value: (
          <span className={css.asWritten} dir="auto">
            {isolateValues(value, "", true)}
          </span>
        ),
      }))}
    />
  );
}

export function RequestReference({
  request,
  space,
  navigation,
  showKey = false,
}: {
  request: Request;
  space?: { href: string; label: string };
  navigation: RouteNavigation;
  showKey?: boolean;
}) {
  const base = useContext(FrameWebBase);
  const { target } = request;
  const shown = shownTarget(target);
  const objectKey =
    !showKey || target.objectKey === target.title
      ? undefined
      : target.objectKey;
  const targetHref = requestTargetHref(base, navigation, target);
  const href =
    targetHref &&
    !target.history &&
    !(request.approval && target.section === "knowledge") &&
    request.targetRequestId &&
    isReleased("focused_view", navigation.released)
      ? requestHref({ ...request, target: { ...target, href: targetHref } })
      : targetHref;
  const spaceHref = allowedRouteHref(base, navigation, space?.href, "space", {
    spaceId: target.spaceId,
  });
  if (!objectKey && shown && space && shown.title === space.label) {
    const linkHref = href ?? spaceHref;
    return linkHref ? (
      <RequestRef
        space={{ label: space.label, href: linkHref }}
        onClick={(event) => {
          followRouteLink(event, linkHref, navigation.onNavigate);
        }}
      />
    ) : (
      <div className={css.reference}>
        <bdi>{space.label}</bdi>
      </div>
    );
  }
  if (spaceHref && space && !shown)
    return (
      <RequestRef
        space={{ ...space, href: spaceHref }}
        onClick={(event) => {
          const node = event.target;
          const clicked =
            node instanceof Element && node.closest("a")?.getAttribute("href");
          if (clicked === spaceHref)
            followRouteLink(event, clicked, navigation.onNavigate);
        }}
      />
    );
  if (spaceHref && space && href)
    return (
      <RequestRef
        space={{ ...space, href: spaceHref }}
        target={
          objectKey || target.title ? { ...target, href, objectKey } : undefined
        }
        onClick={(event) => {
          const node = event.target;
          const clicked =
            node instanceof Element && node.closest("a")?.getAttribute("href");
          if (clicked === spaceHref || clicked === href)
            followRouteLink(event, clicked, navigation.onNavigate);
        }}
      />
    );
  const hasTarget = Boolean(shown && (objectKey || shown.title));
  if (!space && !hasTarget) return null;
  return (
    <div className={css.reference}>
      {spaceHref ? (
        <Link
          href={spaceHref}
          onClick={(event) => {
            followRouteLink(event, spaceHref, navigation.onNavigate);
          }}
        >
          {space?.label}
        </Link>
      ) : (
        space?.label
      )}
      {hasTarget && (
        <span className={css.referenceTarget}>
          {href ? (
            <Link
              href={href}
              onClick={(event) => {
                followRouteLink(event, href, navigation.onNavigate);
              }}
            >
              {objectKey && (
                <>
                  <LtrValue className={css.referenceKey}>
                    {objectKey}
                  </LtrValue>{" "}
                </>
              )}
              <bdi>{target.title}</bdi>
            </Link>
          ) : (
            <>
              {objectKey && (
                <>
                  <LtrValue className={css.referenceKey}>
                    {objectKey}
                  </LtrValue>{" "}
                </>
              )}
              <bdi>{target.title}</bdi>
            </>
          )}
        </span>
      )}
    </div>
  );
}
