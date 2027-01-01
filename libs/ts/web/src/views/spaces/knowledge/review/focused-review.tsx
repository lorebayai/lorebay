"use client";

import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { PageListState } from "../../../../shell/state-view";
import { erasedKnowledgeName } from "../../../../tables/request-name";

import type { ProposalNotMeControl } from "../../../../api/proposal-decision";
import { ProposalDecisionReceipt } from "../../requests/proposal-decision-receipt";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import {
  isTextRead,
  ReadFirstButton,
  readFirstKey,
  TextEnd,
  useTextRead,
} from "@lorebay/ui/read-first";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Link } from "@lorebay/ui/link";
import { Cover } from "@lorebay/ui/cover";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import { ActorMark } from "@lorebay/ui/actor-mark";
import { Icon } from "@lorebay/ui/icon";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { Notice } from "@lorebay/ui/notice";
import { RelativeTime } from "@lorebay/ui/relative-time";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { ProvenanceLine } from "@lorebay/ui/provenance-line";
import {
  ChevronLeft,
  ChevronRight,
  Ellipsis,
  FileText,
  MessageSquare,
  Pencil,
} from "lucide-react";
import {
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
  type ReactNode,
  type Ref,
} from "react";
import { createPortal } from "react-dom";
import { isReleased } from "../../../../capabilities";
import { useHeld } from "../../requests/use-held";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  isPlainLinkClick,
  viewStateKey,
} from "../../../../shell/route-navigation";
import { useForgetKeptDraft, useKeptDraft } from "../../../../shell/kept-draft";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import {
  CommentsPanel,
  commentCount,
  commentsName,
  type RecordComments,
} from "../../comments/comments-panel";
import { ActionRow } from "../../requests/waiting-on-you/action-row";
import { useNotMeMessages } from "../../requests/take-back-dialog";
import { folderHue, knowledgeLinks } from "../library/model";
import {
  knowledgeReceipt,
  knowledgeReceiptValues,
} from "../../requests/knowledge-batch-receipt";
import { emptyReason } from "../../requests/waiting-on-you/decision-reason";
import css from "./focused-review.module.css";
import {
  ReviewChangeActions,
  type TakeBackChange,
  UnapprovableRule,
  canEditChange,
  type FormDraft,
  type FormMode,
} from "./review-change-actions";
import { WithdrawnMeta, WithdrawnOutcome } from "./review-withdrawn";
import {
  ChangeEffects,
  ChangeEvidence,
  StaleNotice,
  StaleWritten,
  WholeEntry,
} from "./review-evidence";
import {
  changeRevision,
  changeStatusCode,
  decisionStatusCode,
  isRuleChange,
  reviewLeftToDecide,
  proposalDecisions,
  reversalApplies,
  reviewAfter,
  reviewChangeKey,
  summaryRevision,
  type ReviewChange as Change,
  type Decision,
  type Decisions,
  type ReviewProposal as Proposal,
  type ReviewContext,
  type ReviewDrafts,
  type ReviewEntryIntent,
  type ReviewEdits,
  type ReviewOpening,
} from "./review-model";
import {
  RuleConfirmation,
  ruleImpact,
  ruleOperation,
  type RuleConfirmationSnapshot,
} from "./rule-confirmation";

const isolate = (value: string) => `\u2068${value}\u2069`;

function RecordedOutcome({ decision }: { decision: Decision }) {
  const t = useTranslations();
  const status = decisionStatusCode(decision);
  const actor = decision.recordedBy?.reviewer;
  return (
    <p className={css.outcome}>
      <span>
        {actor
          ? t.rich("web.knowledge.reviewActions.statusBy", {
              status,
              actor: () => <ActorMark actor={actor} />,
            })
          : t("web.knowledge.status", { status })}
      </span>
      {decision.reason && (
        <span>
          · <bdi>{decision.reason}</bdi>
        </span>
      )}
    </p>
  );
}

export function FocusedReview({
  proposal: latestProposal,
  decisions: allDecisions,
  opening,
  context,
  onViewedChange,
  activeChangeId,
  initialChangeId,
  onSelectChange,
  onActiveChange,
  queued,
  batchSlot,
  footnote,
  phone,
  onDecision,
  onApproveAll,
  onTakeBack,
  onNotMe,
  onEntry,
  onBack,
  backHref,
  focusOnOpen,
  ruleSnapshot,
  completedAction,
  renderChangeAction,
  paneRef,
  comments: recordComments,
  commentsFor,
  onCommentsOpenChange,
  onDismissCommentLink,
  editOnApprove = true,
  onEditFirst,
  approveAll = true,
  outcome,
  formOutcome,
  writesClosed = false,
  decisionsSuspended = false,
  onDeclineDraftChange,
}: {
  proposal: Proposal;
  decisions: Decisions;
  context: ReviewContext;
  opening: ReviewOpening;
  onViewedChange?: (viewed: readonly string[]) => void;
  activeChangeId?: string;
  initialChangeId?: string;
  onSelectChange?: (changeId: string) => void;
  onActiveChange?: (changeId: string | undefined) => void;
  /** Whether the controlling queue has rows for this proposal; without any, the pane steps through it. */
  queued?: boolean;
  /** Where a controlling queue shows this batch's approval. */
  batchSlot?: HTMLElement | null;
  /** Shown after the actions on a computer. */
  footnote?: ReactNode;
  phone: boolean;
  onDecision: (id: string, decision: Decision, commentsOpen?: boolean) => void;
  onApproveAll: (decisions: Decisions) => void;
  onTakeBack?: TakeBackChange;
  onNotMe?: ProposalNotMeControl;
  onEntry?: (id: string, intent?: ReviewEntryIntent) => void;
  onBack?: () => void;
  backHref?: string;
  focusOnOpen: boolean;
  ruleSnapshot?: Omit<RuleConfirmationSnapshot, "proposal" | "agent">;
  completedAction?: ReactNode;
  renderChangeAction?: (change: Change) => ReactNode;
  paneRef?: Ref<HTMLElement>;
  comments?: RecordComments;
  commentsFor?: (change: Change) => RecordComments | undefined;
  onCommentsOpenChange?: (open: boolean) => void;
  onDismissCommentLink?: () => void;
  editOnApprove?: boolean;
  /** Opens a change's text in the entry editor. */
  onEditFirst?: (changeId: string) => void;
  approveAll?: boolean;
  outcome?: WriteOutcome;
  /** The last write's outcome, for a form that covers the page's own line. */
  formOutcome?: WriteOutcome;
  writesClosed?: boolean;
  decisionsSuspended?: boolean;
  onDeclineDraftChange?: (written: boolean) => void;
}) {
  const t = useTranslations();
  const notMeWords = useNotMeMessages();
  const format = useFormats();
  const revisionsOf = (of: Proposal) => of.changes.map(changeRevision).join();
  // An entry edit keeps the revision and can leave a move's words alone; only the hash moves.
  // A change approved with the reader's own edit reads as they wrote it, without asking.
  const texts = (of: Proposal) =>
    JSON.stringify(
      of.changes
        .filter((change) => !allDecisions[change.id]?.edited)
        .map((change) => [
          changeRevision(change),
          change.hash,
          change.summary,
          change.before,
          change.after,
        ]),
    );
  const revisedSince = latestProposal.changes
    .flatMap((change) => change.revisedAt ?? [])
    .sort()
    .at(-1);
  // A revised change stays as it was read until its reader asks for the new one.
  const {
    shown: proposal,
    held,
    show,
  } = useHeld(
    latestProposal,
    (drawn) =>
      drawn.id === latestProposal.id &&
      latestProposal.condition !== "decided" &&
      !latestProposal.erasure &&
      !latestProposal.changes.some(
        (change) =>
          change.erasure &&
          !drawn.changes.find(({ id }) => id === change.id)?.erasure,
      ) &&
      texts(drawn) !== texts(latestProposal),
  );
  const inheritedBase = useContext(FrameWebBase);
  const base = context.webBase ?? inheritedBase;
  const { navigation } = context;
  const back = allowedRouteHref(base, navigation, backHref, "knowledge");
  const backAllowed = !!(back || (!backHref && onBack));
  function leaveReview() {
    if (back) {
      if (navigation.onNavigate) navigation.onNavigate(back);
      else window.location.assign(back);
    } else if (!backHref) onBack?.();
  }
  const { changes } = proposal;
  const revisions = new Map(
    changes.flatMap((change) =>
      change.stale
        ? []
        : [[change.id, reviewChangeKey(proposal.id, change)] as const],
    ),
  );
  const reversing = proposal.condition === "reversing";
  const decisions = proposalDecisions(proposal, allDecisions);
  const ruleChanges = changes.filter((change) => isRuleChange(change, context));
  const ruleIds = new Set(ruleChanges.map(({ id }) => id));
  const first = changes[0];
  const reversalEntry =
    reversing && first
      ? context.entries.find(({ id }) => id === first.entryId)
      : undefined;
  const reversalBlocked =
    reversing &&
    (!first ||
      !reversalEntry ||
      Boolean(reversalEntry.removed) ||
      Boolean(first.noApproveDecision) ||
      !reversalApplies(reversalEntry.body, first));
  const { reviewer } = context;
  const headingId = useId();
  const [viewed, setViewed] = useState(
    () =>
      new Map(
        opening.viewed.flatMap((id) => {
          const revision = revisions.get(id);
          return revision === undefined ? [] : [[id, revision] as const];
        }),
      ),
  );
  const seen = new Map(
    [...viewed].filter(([id, revision]) => revisions.get(id) === revision),
  );
  if (seen.size !== viewed.size) setViewed(seen);
  const [phoneEnd, setPhoneEnd] = useState(!!opening.end);
  const [ownOpen, setOwnOpen] = useState(
    initialChangeId ?? changes[0]?.id ?? "",
  );
  const open = activeChangeId ?? ownOpen;
  // A decision moves on only once it is recorded, so a refused one stays in view.
  const [awaiting, setAwaiting] = useState<{ decided: string; next: string }>();
  if (awaiting && decisions[awaiting.decided]) {
    setAwaiting(undefined);
    setOwnOpen(awaiting.next);
  }
  const [confirmation, setConfirmation] = useState<string | null>(
    opening.confirmation && first && ruleIds.has(first.id)
      ? (revisions.get(first.id) ?? null)
      : null,
  );
  const availableKeys = new Set(revisions.values());
  const [ruleDraftsByRevision, setRuleDrafts] = useState(
    () => new Map<string, ReviewEdits>(),
  );
  const currentDrafts = new Map(
    [...ruleDraftsByRevision].filter(([revision]) =>
      availableKeys.has(revision),
    ),
  );
  if (currentDrafts.size !== ruleDraftsByRevision.size)
    setRuleDrafts(currentDrafts);
  const ruleDrafts: ReviewDrafts = Object.fromEntries(
    [...revisions].flatMap(([id, revision]) => {
      const draft = currentDrafts.get(revision);
      return draft === undefined ? [] : [[id, draft]];
    }),
  );
  const { markdown: links } = knowledgeLinks(
    context.preview(proposal, {}),
    context.baseHref,
    undefined,
    { base, navigation },
  );
  const [formState, setForm] = useState<{
    mode: FormMode;
    revision: string;
  } | null>(() => {
    const revision = revisions.get(open);
    return opening.form && revision !== undefined
      ? { mode: opening.form, revision }
      : null;
  });
  const [formDraft, setFormDraft] = useState<FormDraft>({ focus: true });
  const [keptDecline, setKeptDecline] = useState(false);
  const activeHeading = useRef<HTMLElement>(null);
  const paneBody = useRef<HTMLDivElement>(null);
  const editTrigger = useRef<HTMLButtonElement>(null);
  const declineTrigger = useRef<HTMLButtonElement>(null);
  const restoreForm = useRef<FormMode | null>(null);
  const focusNext = useRef(focusOnOpen);
  const focusReady = useRef<HTMLButtonElement>(null);
  const lastFocus = useRef(false);
  const [openCommentsFor, setOpenCommentsFor] = useState<string>();
  const [dismissedCommentLink, setDismissedCommentLink] = useState<string>();
  const commentsButton = useRef<HTMLButtonElement>(null);
  const restoreComments = useRef(false);
  const sheetFoot = useRef<HTMLDivElement>(null);
  const sheetReturn = useRef<"launcher" | "heading">("launcher");
  const settleFocus = useRef<"sheet" | "heading" | null>(null);
  const paneFoot = useRef<HTMLElement>(null);
  const single = changes.length === 1;
  const rule = single ? ruleChanges[0] : undefined;
  const current = changes.find(({ id }) => id === open) ?? changes[0];
  const currentId = current?.id;
  const reportActiveChange = useEffectEvent((id: string | undefined) => {
    onActiveChange?.(id);
  });
  useEffect(() => {
    reportActiveChange(currentId);
  }, [currentId]);
  const decidedElsewhere = proposal.condition === "decided";
  // A decided proposal has no end screen, so its changes and menu stay on screen.
  const atEnd = phone && phoneEnd && !decidedElsewhere;
  const comments =
    current &&
    !current.erasure &&
    !proposal.erasure &&
    !proposal.erasedAt &&
    isReleased("comments", navigation.released)
      ? commentsFor
        ? commentsFor(current)
        : recordComments
      : undefined;
  const linkedComment = comments?.linkedCommentId;
  const linkKey = linkedComment && `${comments.recordId}:${linkedComment}`;
  if (openCommentsFor !== undefined && openCommentsFor !== current?.id)
    setOpenCommentsFor(undefined);
  const commentsOpen = Boolean(
    !atEnd &&
    comments &&
    (openCommentsFor === current?.id ||
      (linkKey && dismissedCommentLink !== linkKey)),
  );
  const commentsSheet = phone && commentsOpen && comments;
  const reportCommentsOpen = useEffectEvent((open: boolean) => {
    onCommentsOpenChange?.(open);
  });
  useEffect(() => {
    reportCommentsOpen(commentsOpen);
  }, [commentsOpen]);
  // A confirmation belongs to the change on screen; picking another closes it.
  if (
    confirmation !== null &&
    (!current || revisions.get(current.id) !== confirmation)
  )
    setConfirmation(null);
  const formChange = current;
  const formRevision =
    formChange &&
    (revisions.get(formChange.id) ??
      (formChange.stale
        ? reviewChangeKey(proposal.id, formChange)
        : undefined));
  // A change can drop out for a render, as when it is withdrawn; its reason waits for it.
  const [reasonFor, setReasonFor] = useState(formChange?.id);
  if (formChange && formChange.id !== reasonFor) setReasonFor(formChange.id);
  // A reason stays with its change until a decision on it is recorded.
  const [reason, setReason, reasonRestored] = useKeptDraft(
    reasonFor,
    "review",
    emptyReason,
  );
  const typedDecline = Boolean(formState?.mode === "decline" && reason.text);
  const forgetReason = useForgetKeptDraft();
  useEffect(() => {
    for (const [id, decision] of Object.entries(decisions))
      if (decision) forgetReason(id);
  }, [decisions, forgetReason]);
  const [reopened, setReopened] = useState<string>();
  // A reason kept from before a reload opens its form again, without taking focus.
  if (
    reasonRestored &&
    (reason.text || reason.selectedId) &&
    formChange &&
    formRevision !== undefined &&
    reopened !== formRevision &&
    !decisions[formChange.id] &&
    proposal.condition !== "decided" &&
    !writesClosed
  ) {
    setReopened(formRevision);
    setForm({ mode: "decline", revision: formRevision });
    setFormDraft({ focus: false });
  }
  if (formState?.mode === "decline" && formChange && decisions[formChange.id]) {
    setForm(null);
    setReason(emptyReason);
  }
  if (writesClosed && typedDecline && !keptDecline) setKeptDecline(true);
  if (!typedDecline && keptDecline) setKeptDecline(false);
  const readOnlyDecline =
    typedDecline &&
    (writesClosed || (keptDecline && proposal.condition === "decided"));
  const form = readOnlyDecline
    ? "decline"
    : formState?.revision === formRevision
      ? (formState?.mode ?? null)
      : null;
  if (formState && !form) setForm(null);
  useLayoutEffect(() => {
    onDeclineDraftChange?.(form === "decline" && typedDecline);
  }, [form, typedDecline, onDeclineDraftChange]);
  const actionSize = phone ? "touch" : "lg";
  const ownParty = proposal.condition === "own-party";
  const viewer = proposal.condition === "viewer";
  const pending = decidedElsewhere
    ? []
    : changes.filter(
        ({ id, stale, withdrawn, erasure }) =>
          !stale && !withdrawn && !erasure && !decisions[id],
      );
  const stale = changes.filter(
    (change) => change.stale && !change.withdrawn && !decisions[change.id],
  );
  const withdrawnChanges = changes.filter((change) => change.withdrawn);
  const reviewable = changes.filter(
    (change) => !change.stale && !change.withdrawn && !change.erasure,
  );
  const declined = changes.filter(
    ({ id, takenBackBy }) => !takenBackBy && decisions[id]?.kind === "declined",
  ).length;
  const approved = changes.filter(
    ({ id, takenBackBy }) => !takenBackBy && decisions[id]?.kind === "approved",
  ).length;
  const isViewed = (id: string) => seen.has(id) || Boolean(decisions[id]);
  const statusCodeFor = (change: Change) =>
    change.takenBackBy
      ? "takenBack"
      : changeStatusCode(
          decisions[change.id],
          ownParty || !approveAll ? undefined : isViewed(change.id),
          change.stale,
          Boolean(change.withdrawn),
        );
  const statusFor = (change: Change) => {
    const status = statusCodeFor(change);
    return status ? t("web.knowledge.status", { status }) : undefined;
  };
  const pendingIds = new Set(pending.map(({ id }) => id));
  const impactFor = (change: Change) =>
    ruleIds.has(change.id) && pendingIds.has(change.id) && !viewer
      ? ruleImpact(
          t,
          format,
          context,
          change,
          reviewAfter(
            change,
            decisions[change.id] ?? ruleDrafts[change.id],
            context,
          ),
        )
      : undefined;
  const readKeyFor = (change: Change) => {
    const rev =
      revisions.get(change.id) ?? reviewChangeKey(proposal.id, change);
    const after = reviewAfter(
      change,
      decisions[change.id] ?? ruleDrafts[change.id],
      context,
    );
    return readFirstKey("review-change", rev, after, change.hash ?? "");
  };
  const changeKeys = Object.fromEntries(
    changes.map((change) => [change.id, readKeyFor(change)]),
  );
  const activeReadKey = current && changeKeys[current.id];
  useTextRead(activeReadKey);
  const firstUnread = pending.find(
    (change) => !isTextRead(changeKeys[change.id]),
  );
  const viewedCount = reviewable.filter(({ id }) => isViewed(id)).length;
  const hasPendingRule = pending.some(({ id }) => ruleIds.has(id));
  const approvable = changes.some((change) => !change.unapprovable);
  const decisionLocked = held || decisionsSuspended;
  const batchReady =
    !decisionLocked &&
    !ownParty &&
    !viewer &&
    !reversalBlocked &&
    pending.length > 0 &&
    viewedCount === reviewable.length &&
    !firstUnread &&
    !hasPendingRule;
  const confirmationRule =
    !ownParty && !viewer && !reversalBlocked
      ? pending.find(
          ({ id, unapprovable }) =>
            !unapprovable &&
            revisions.get(id) === confirmation &&
            ruleIds.has(id),
        )
      : undefined;
  const confirmationDraft =
    confirmationRule && !confirmationRule.stepUp
      ? ruleDrafts[confirmationRule.id]
      : undefined;
  const impact =
    confirmationRule &&
    ruleImpact(
      t,
      format,
      context,
      confirmationRule,
      reviewAfter(confirmationRule, confirmationDraft, context),
    );
  const counts = {
    approved,
    declined,
    withdrawn: withdrawnChanges.length,
    stale: stale.length,
    takenBack: changes.filter(({ takenBackBy }) => takenBackBy).length,
  };
  const hasRecordedReviewer = reviewable.some(
    ({ id }) => decisions[id]?.recordedBy,
  );
  const batchReceipt = pending.length
    ? t("web.knowledgeReview.focusedReview.viewedOf", {
        viewed: format.number(viewedCount),
        total: format.number(reviewable.length),
      })
    : (approved || declined) && !counts.takenBack && !hasRecordedReviewer
      ? t.rich("web.knowledgeReview.focusedReview.receiptBy", {
          ...knowledgeReceiptValues(counts),
          actor: () => <ActorMark actor={reviewer} />,
        })
      : knowledgeReceipt(t, counts);

  const latest = useRef<{
    revisions: ReadonlyMap<string, string>;
    viewed: Map<string, string>;
    onViewedChange: typeof onViewedChange;
    batchReady: boolean;
    pending: readonly Change[];
    approvalAllowed: boolean;
    decisionAllowed: boolean;
  } | null>(null);
  useLayoutEffect(() => {
    const lostViewed =
      latest.current &&
      [...latest.current.viewed.keys()].some((id) => !seen.has(id));
    latest.current = {
      revisions,
      viewed: seen,
      onViewedChange,
      batchReady,
      pending,
      approvalAllowed: !ownParty && !reversalBlocked,
      decisionAllowed:
        !held &&
        !decisionsSuspended &&
        !writesClosed &&
        !viewer &&
        !decidedElsewhere,
    };
    if (lostViewed) onViewedChange?.([...seen.keys()]);
  });
  useLayoutEffect(
    () => () => {
      latest.current = null;
    },
    [],
  );

  useLayoutEffect(() => {
    if (!focusNext.current) return;
    focusNext.current = false;
    if (phone) paneBody.current?.scrollTo(0, 0);
    activeHeading.current?.focus({ preventScroll: phone });
  }, [phone, confirmation, open, phoneEnd]);

  useLayoutEffect(() => {
    if (restoreForm.current) {
      const target =
        restoreForm.current === "edit" ? editTrigger : declineTrigger;
      restoreForm.current = null;
      (target.current ?? activeHeading.current)?.focus();
    }
    if (!lastFocus.current || form === "decline") return;
    lastFocus.current = false;
    if (focusReady.current && batchReady) {
      focusReady.current.focus();
    } else {
      activeHeading.current?.focus();
    }
  }, [batchReady, form, viewedCount, decisions]);

  useLayoutEffect(() => {
    const target = settleFocus.current;
    if (!target) return;
    settleFocus.current = null;
    // The pane behind the sheet is inert, so the sheet takes focus back as it does on opening.
    if (target === "sheet")
      sheetFoot.current?.closest<HTMLElement>('[role="dialog"]')?.focus();
    else activeHeading.current?.focus();
  }, [decisions, proposal.condition, proposal.changes]);

  const [paneScrolls, setPaneScrolls] = useState(false);
  useLayoutEffect(() => {
    const element = paneBody.current;
    if (!element || phone) return;
    const update = () => {
      setPaneScrolls(element.scrollHeight > element.clientHeight + 1);
    };
    update();
    const observer = new ResizeObserver(update);
    observer.observe(element);
    for (const child of element.children) observer.observe(child);
    return () => {
      observer.disconnect();
    };
  }, [phone, open, current?.id, commentsOpen]);

  useLayoutEffect(() => {
    if (commentsOpen || !restoreComments.current) return;
    restoreComments.current = false;
    commentsButton.current?.focus();
  }, [commentsOpen]);

  const sheetFinalFocus = useCallback(
    () =>
      sheetReturn.current === "heading"
        ? activeHeading.current
        : commentsButton.current,
    [],
  );

  const markViewed = useCallback((id: string, revision: string) => {
    const active = latest.current;
    if (
      !active ||
      active.revisions.get(id) !== revision ||
      active.viewed.has(id)
    )
      return;
    const next = new Map(active.viewed).set(id, revision);
    active.viewed = next;
    setViewed(next);
    active.onViewedChange?.([...next.keys()]);
  }, []);

  function showComments(open: boolean) {
    setFormDraft((draft) => (draft.focus ? { ...draft, focus: false } : draft));
    setOpenCommentsFor(open ? current?.id : undefined);
    if (!open && linkKey) {
      setDismissedCommentLink(linkKey);
      onDismissCommentLink?.();
    }
  }

  function leaveComments() {
    if (!commentsOpen) return;
    sheetReturn.current = "heading";
    showComments(false);
  }

  function openForm(mode: FormMode) {
    if (formRevision === undefined) return;
    setFormDraft({ focus: true });
    setForm({ mode, revision: formRevision });
  }

  function revealChange(id: string) {
    leaveComments();
    setForm(null);
    setAwaiting(undefined);
    focusNext.current = true;
    setPhoneEnd(false);
    setOwnOpen(id);
    onSelectChange?.(id);
  }

  function finish(change: Change, decision: Decision) {
    const revision = reviewChangeKey(proposal.id, change);
    const currentAllows = () => {
      const active = latest.current;
      if (!active?.decisionAllowed) return false;
      if (change.stale) return decision.kind === "declined";
      return (
        active.revisions.get(change.id) === revision &&
        active.pending.some(({ id }) => id === change.id) &&
        (decision.kind === "declined" || active.approvalAllowed)
      );
    };
    if (!currentAllows()) return;
    markViewed(change.id, revision);
    if (!currentAllows()) return;
    // A decline's form holds its reason until the decision is recorded.
    if (decision.kind !== "declined") setForm(null);
    const following =
      !onSelectChange && pending.find(({ id }) => id !== change.id);
    if (commentsSheet) settleFocus.current = "sheet";
    else if (following && !commentsOpen) {
      focusNext.current = true;
      setAwaiting({ decided: change.id, next: following.id });
    } else lastFocus.current = true;
    onDecision(
      change.id,
      { ...decision, revision: changeRevision(change) },
      commentsOpen,
    );
  }

  function openStepUp(change: Change) {
    const revision = reviewChangeKey(proposal.id, change);
    if (latest.current?.revisions.get(change.id) !== revision) return;
    leaveComments();
    focusNext.current = true;
    setForm(null);
    setConfirmation(revision);
  }

  function closeStepUp() {
    focusNext.current = true;
    setConfirmation(null);
  }

  function showNewVersion() {
    settleFocus.current = commentsSheet ? "sheet" : "heading";
    show();
  }

  function submitBatch() {
    const active = latest.current;
    if (
      !batchReady ||
      !active?.batchReady ||
      active.pending.length !== pending.length ||
      pending.some(
        (change) =>
          active.revisions.get(change.id) !==
            reviewChangeKey(proposal.id, change) ||
          !isTextRead(changeKeys[change.id]),
      ) ||
      active.pending.some(
        (change) => !pending.some(({ id }) => id === change.id),
      )
    )
      return;
    settleFocus.current = commentsSheet ? "sheet" : "heading";
    onApproveAll(
      Object.fromEntries(
        pending.map((change) => [
          change.id,
          {
            kind: "approved",
            revision: changeRevision(change),
          } satisfies Decision,
        ]),
      ),
    );
  }

  const actions = {
    held: decisionLocked,
    decisions,
    phone,
    ownParty,
    mine: proposal.mine,
    onTakeBack:
      onTakeBack &&
      (async (changeId: string) => {
        const target = commentsSheet ? "sheet" : "heading";
        const unanswered = await onTakeBack(proposal, changeId);
        if (!unanswered) settleFocus.current = target;
        return unanswered;
      }),
    decidedElsewhere,
    form,
    readOnlyDecline,
    draft: { ...formDraft, decline: reason },
    reviewer,
    agent: proposal.agent,
    revised: proposal.condition === "revised",
    folders: context.folders,
    ruleDrafts,
    ruleIds,
    editOnApprove,
    declineTrigger,
    isViewed,
    onOpenForm: openForm,
    onDraftChange: ({ decline = emptyReason, ...next }: FormDraft) => {
      setFormDraft(next);
      setReason(decline);
    },
    declineOutcome: formOutcome,
    onCancelForm: () => {
      if (form === "decline") setReason(emptyReason);
      restoreForm.current = form;
      setForm(null);
    },
    onConfirm: (change: Change, edits?: ReviewEdits) => {
      const revision = reviewChangeKey(proposal.id, change);
      if (latest.current?.revisions.get(change.id) !== revision) return;
      if (edits !== undefined) {
        if (change.stepUp) return;
        setRuleDrafts((previous) => new Map(previous).set(revision, edits));
      }
      openStepUp(change);
    },
    onDecision: finish,
  };

  const approvalLabel =
    pending.length === changes.length
      ? t("web.knowledgeReview.focusedReview.approveAll", {
          count: format.number(changes.length),
        })
      : pending.length > 1
        ? t("web.knowledgeReview.focusedReview.approveOther", {
            count: format.number(pending.length),
          })
        : t("web.knowledgeReview.focusedReview.approveOne");

  const Heading = phone ? DialogTitle : "h2";
  const headingProps = {
    ref: (node: HTMLElement | null) => {
      activeHeading.current = node;
    },
    tabIndex: -1,
    "data-review-heading": "",
    onKeyDown: (event: KeyboardEvent<HTMLElement>) => {
      if (event.key !== "ArrowLeft" || event.target !== event.currentTarget)
        return;
      event.preventDefault();
      if (confirmation) closeStepUp();
      else if (backAllowed) leaveReview();
    },
    ...(!phone && { id: headingId }),
  };

  function closeComments() {
    restoreComments.current = true;
    showComments(false);
  }

  const words =
    pending.length === 0
      ? stale.length
        ? t("web.knowledgeReview.focusedReview.needsRedoing")
        : t("web.knowledgeReview.focusedReview.reviewComplete")
      : rule
        ? t("web.knowledgeReview.focusedReview.reviewRuleTitle", {
            title: isolate(proposal.title),
          })
        : reviewLeftToDecide(t, proposal, pending, format.number(1));
  // The visible title is the entry's, so the sentence that says what is reviewed names the pane.
  const paneName =
    pending.length > 0 && !confirmationRule && !proposal.erasure && !reversing
      ? words
      : undefined;

  const segment =
    current?.folderPath?.[0] ??
    current?.destinationPath?.[0] ??
    proposal.folder;
  const hue =
    atEnd ||
    (current && ruleIds.has(current.id)) ||
    segment === "rules" ||
    segment === "view/rules"
      ? "rules"
      : folderHue(segment);
  const index = changes.findIndex(({ id }) => id === current?.id);
  const before = changes[index - 1];
  const after = changes[index + 1];
  const position = {
    position: format.number(index + 1),
    total: format.number(changes.length),
  };

  function goNext() {
    const first = changes[0];
    if (after) revealChange(after.id);
    else if (firstUnread) revealChange(firstUnread.id);
    else if (phone && decidedElsewhere && first) revealChange(first.id);
    else if (phone) {
      leaveComments();
      focusNext.current = true;
      setPhoneEnd(true);
    }
  }

  const actionable =
    !!current &&
    pendingIds.has(current.id) &&
    !viewer &&
    !held &&
    !writesClosed &&
    !reversing &&
    !confirmation &&
    !proposal.erasure &&
    !(proposal.condition === "revised" && !isViewed(current.id));
  const editable =
    actionable &&
    canEditChange(current, {
      editOnApprove,
      ownParty,
      rule: ruleIds.has(current.id),
      folders: context.folders,
    });
  const editInPage =
    actionable && !decisionsSuspended && onEditFirst && current.editable
      ? () => {
          onEditFirst(current.id);
        }
      : undefined;
  const canEditText = editable || Boolean(editInPage);
  const more = !atEnd && (canEditText || (comments && !proposal.erasure)) && (
    <Menu presentation={phone ? "sheet" : "auto"}>
      <MenuTrigger
        render={
          <IconButton
            ref={(node) => {
              commentsButton.current = node;
              editTrigger.current = node;
            }}
            className={css.more}
            size="page-action"
            icon={Ellipsis}
            label={t("web.knowledgeReview.queue.more")}
          />
        }
      />
      <MenuContent align="end">
        {canEditText && (
          <MenuItem
            onClick={() => {
              if (editInPage) editInPage();
              else openForm("edit");
            }}
          >
            <Icon icon={Pencil} />
            {t("web.knowledgeReview.queue.editFirst")}
          </MenuItem>
        )}
        {comments && (
          <MenuItem
            onClick={() => {
              sheetReturn.current = "launcher";
              if (phone || !commentsOpen) showComments(true);
              else closeComments();
            }}
          >
            <Icon icon={MessageSquare} />
            {commentsName(t)}
            {commentCount(comments) !== undefined && (
              <span className={css.menuCount}>{commentCount(comments)}</span>
            )}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
  const switcher = !confirmation && changes.length > 1 && !atEnd && (
    <>
      {!phone && !queued && (
        <>
          <IconButton
            className={css.more}
            size="page-action"
            icon={ChevronLeft}
            label={t("web.knowledgeReview.queue.previous")}
            disabled={!before}
            focusableWhenDisabled
            onClick={() => {
              if (before) revealChange(before.id);
            }}
          />
          <span className={css.position}>
            {t("web.knowledgeReview.queue.position", position)}
          </span>
        </>
      )}
      {(phone || !queued) && (
        <IconButton
          className={css.more}
          size="page-action"
          icon={ChevronRight}
          label={t("web.knowledgeReview.queue.next")}
          disabled={!phone && !after && !firstUnread}
          focusableWhenDisabled
          onClick={goNext}
        />
      )}
    </>
  );
  const phoneBack = !phone
    ? undefined
    : confirmation
      ? {
          label: t("web.knowledgeReview.focusedReview.backToRuleChange"),
          onBack: closeStepUp,
        }
      : backAllowed
        ? {
            label:
              changes.length > 1
                ? t(
                    "web.knowledgeReview.queue.position",
                    atEnd
                      ? { ...position, position: position.total }
                      : position,
                  )
                : t("web.knowledgeReview.focusedReview.backToReview"),
            name:
              changes.length > 1
                ? t(
                    "web.knowledgeReview.queue.back",
                    atEnd
                      ? { ...position, position: position.total }
                      : position,
                  )
                : undefined,
            href: back || undefined,
            onBack: (event: MouseEvent<HTMLElement>) => {
              if (back) followRouteLink(event, back, navigation.onNavigate);
              else onBack?.();
            },
          }
        : undefined;

  function renderPane(
    title: ReactNode,
    body: ReactNode,
    foot?: ReactNode,
    {
      aside,
      below,
      compact,
    }: { aside?: ReactNode; below?: ReactNode; compact?: boolean } = {},
  ) {
    const completed =
      !proposal.erasure &&
      !proposal.erasedAt &&
      !proposal.changes.every((change) => change.erasure) &&
      pending.length === 0 &&
      stale.every((change) => change.staleReason === "removed") &&
      completedAction;
    const pinned = (held || foot || completed) && (
      <>
        {held && (
          <Notice className={css.held} tone="warning" role="status">
            <span className={css.heldMessage}>
              {revisionsOf(proposal) === revisionsOf(latestProposal)
                ? t("web.knowledgeReview.focusedReview.entryChanged")
                : t.rich("web.knowledgeReview.focusedReview.revisedSince", {
                    name: () => <bdi>{latestProposal.agent}</bdi>,
                    when: () =>
                      revisedSince && (
                        <RelativeTime
                          dateTime={revisedSince}
                          variant="sentence"
                        />
                      ),
                  })}
            </span>{" "}
            <Link render={<button type="button" />} onClick={showNewVersion}>
              {t("web.knowledgeReview.focusedReview.showNewVersion")}
            </Link>
          </Notice>
        )}
        {foot}
        {completed && <div className={css.completedAction}>{completed}</div>}
      </>
    );
    const atFoot = phone && !commentsSheet && (pinned || below);
    const pane = (
      <div className={css.pane}>
        <section
          className={css.review}
          ref={paneRef}
          data-phone={phone || undefined}
          aria-label={paneName}
          aria-labelledby={paneName || phone ? undefined : headingId}
        >
          <Cover
            variant="entry"
            title={typeof title === "string" ? title : entryTitle}
            titleNode={<Heading {...headingProps}>{title}</Heading>}
            hue={hue}
            phoneBack={phoneBack}
          >
            {(switcher || more) && (
              <div className={css.coverActions}>
                {switcher}
                {more}
              </div>
            )}
          </Cover>
          <div
            className={css.paneBody}
            ref={paneBody}
            tabIndex={phone || paneScrolls ? 0 : undefined}
            role={phone ? "region" : undefined}
            aria-label={
              phone
                ? t("web.knowledgeReview.focusedReview.proposalDetails")
                : undefined
            }
            data-pinned={atFoot ? "" : undefined}
            data-compact={compact || undefined}
          >
            <div className={css.column}>
              <div className={css.main}>{body}</div>
              {aside && <div className={css.aside}>{aside}</div>}
              {!phone && (pinned || footnote) && (
                <div className={css.actions}>
                  {pinned}
                  {footnote}
                </div>
              )}
            </div>
          </div>
          {atFoot && (
            <footer ref={paneFoot} className={css.cardFoot}>
              <div className={css.footScroll}>
                {pinned}
                {below}
              </div>
            </footer>
          )}
        </section>
      </div>
    );
    const commentsOverlay =
      commentsOpen && comments
        ? linkKey && dismissedCommentLink === linkKey
          ? { ...comments, linkedCommentId: undefined }
          : comments
        : undefined;
    const overlay = (
      <OverlayPresence
        selection={commentsOverlay}
        selectionKey={
          commentsOverlay
            ? viewStateKey(
                commentsOverlay.namespaceId,
                commentsOverlay.recordId,
              )
            : undefined
        }
        canShow={(record) =>
          !proposal.erasure &&
          record.namespaceId === comments?.namespaceId &&
          record.recordId === comments.recordId
        }
      >
        {(record, lifecycle) => (
          <CommentsPanel
            {...lifecycle}
            record={record}
            layout="proposal"
            phone={phone}
            autoFocus={!phone}
            footer={
              phone &&
              lifecycle.open &&
              pinned && (
                <div ref={sheetFoot} className={css.sheetFoot}>
                  {pinned}
                </div>
              )
            }
            onClose={() => {
              showComments(false);
            }}
            finalFocus={sheetFinalFocus}
          />
        )}
      </OverlayPresence>
    );
    if (!phone) {
      return (
        <>
          {pane}
          {overlay}
        </>
      );
    }

    return (
      <Dialog
        open
        presentation="dialog"
        onOpenChange={(open) => {
          if (!open && backAllowed) leaveReview();
        }}
      >
        <DialogBackdrop className={css.phoneBackdrop} />
        <DialogContent className={css.phonePane} initialFocus="content">
          {pane}
          {overlay}
        </DialogContent>
      </Dialog>
    );
  }

  const entryId = current?.entryId;
  const entryHref =
    entryId &&
    allowedRouteHref(
      base,
      navigation,
      context.entryHref?.(entryId),
      "knowledge",
    );
  const entryTitle = reversalEntry?.name ?? current?.title ?? proposal.title;
  const entryLink = (title: string) =>
    entryId && entryHref && onEntry ? (
      <Link
        variant="inline"
        dir="auto"
        render={<a href={entryHref} />}
        onClick={(event) => {
          if (!isPlainLinkClick(event)) return;
          event.preventDefault();
          onEntry(entryId);
        }}
      >
        {title}
      </Link>
    ) : (
      <bdi>{title}</bdi>
    );

  function byline(change?: Change) {
    if (reversing) {
      return (
        <p className={css.who}>
          <span>
            {t("web.knowledgeReview.focusedReview.brandByRule", {
              brand: t("brand"),
            })}{" "}
            {t.rich("web.knowledgeReview.focusedReview.forSponsor", {
              sponsor: proposal.sponsor,
              person: (name) => <bdi>{name}</bdi>,
            })}
          </span>
        </p>
      );
    }
    const act = !change
      ? "other"
      : change.kind === "new"
        ? "new"
        : change.kind === "remove"
          ? "removal"
          : ruleIds.has(change.id)
            ? "rule"
            : change.kind === "move"
              ? "move"
              : change.kind === "rename"
                ? "rename"
                : "other";
    const own = proposal.mine === "person";
    const past =
      decidedElsewhere ||
      Boolean(proposal.erasure) ||
      Boolean(
        change &&
        (change.stale ||
          change.withdrawn ||
          change.erasure ||
          decisions[change.id]),
      );
    const name = () => (
      <strong>
        <bdi>{proposal.person?.name ?? proposal.agent}</bdi>
      </strong>
    );
    return (
      <p className={css.who}>
        {proposal.person ? (
          <Avatar size="sm" aria-hidden>
            <AvatarFallback>{proposal.person.initials}</AvatarFallback>
          </Avatar>
        ) : (
          <AgentMark
            name={proposal.agent}
            bareName={proposal.bareAgentName}
            harness={proposal.harness}
            badge="corner"
            hideName
          />
        )}
        <span>
          {past
            ? own
              ? t("web.knowledgeReview.change.bylinePastYou", { act })
              : t.rich("web.knowledgeReview.change.bylinePast", { act, name })
            : own
              ? t("web.knowledgeReview.change.bylineYou", { act })
              : t.rich("web.knowledgeReview.change.byline", { act, name })}
        </span>
      </p>
    );
  }

  const viewerFoot = (
    <CapabilityLine cause="read-only" className={css.outcome}>
      {proposal.adminDecides
        ? t("web.knowledgeReview.focusedReview.adminDecidesRule")
        : t("web.knowledgeReview.focusedReview.viewerCanRead")}
    </CapabilityLine>
  );

  function showRestFromComments(id: string) {
    leaveComments();
    revealChange(id);
  }

  function changeFoot(change: Change) {
    const foot = changeActions(change);
    if (!change.takenBackBy && !change.decision) return foot;
    return (
      <div className={css.outcomes}>
        {foot}
        {change.takenBackBy ? (
          <ProvenanceLine
            segments={[
              {
                kind: "text",
                text: notMeWords.takenBackBy(change.takenBackBy),
              },
            ]}
          />
        ) : (
          change.decision && (
            <ProposalDecisionReceipt
              decision={change.decision}
              proposalId={change.id}
              phone={phone}
              control={writesClosed || decisionLocked ? undefined : onNotMe}
            />
          )
        )}
      </div>
    );
  }

  function changeActions(change: Change) {
    if (change.takenBackBy && decisions[change.id]) return;
    const textKey = changeKeys[change.id];
    return viewer &&
      !decisions[change.id] &&
      !change.stale &&
      !change.withdrawn &&
      !readOnlyDecline ? (
      viewerFoot
    ) : (
      <ReviewChangeActions
        change={change}
        textKey={textKey}
        onShowRest={
          commentsOpen
            ? () => {
                showRestFromComments(change.id);
              }
            : undefined
        }
        {...actions}
      />
    );
  }

  if (changes.length === 0 && proposal.erasedAt) {
    const erased = (
      <div className={css.pane}>
        <section
          className={css.erasedPage}
          ref={paneRef}
          data-phone={phone || undefined}
        >
          <PageListState
            title={
              <span {...headingProps}>
                {erasedKnowledgeName(t, proposal.erasedAt)}
              </span>
            }
            line={t("web.knowledgeReview.focusedReview.erasedNote")}
            action={{
              label: t("web.knowledgeReview.focusedReview.backToReview"),
              onClick: leaveReview,
            }}
          />
        </section>
      </div>
    );
    return phone ? (
      <Dialog
        open
        presentation="dialog"
        onOpenChange={(open) => {
          if (!open && backAllowed) leaveReview();
        }}
      >
        <DialogBackdrop className={css.phoneBackdrop} />
        <DialogContent className={css.phonePane} initialFocus="content">
          <VisuallyHidden render={<DialogTitle />}>
            {t("web.knowledgeReview.reviewView.title")}
          </VisuallyHidden>
          {erased}
        </DialogContent>
      </Dialog>
    ) : (
      erased
    );
  }

  if (proposal.erasure) {
    const { erasure } = proposal;
    const recorded = changes.flatMap(({ id }) => {
      const decision = decisions[id];
      return decision ? [{ id, decision }] : [];
    });
    return renderPane(
      t.rich(
        erasure.name
          ? "web.knowledgeReview.focusedReview.erasedTitle"
          : "web.knowledgeReview.focusedReview.erasedTitleUnknown",
        {
          name: erasure.name ?? "",
          date: erasure.date,
          person: (name) => <bdi>{name}</bdi>,
          when: (value) => <time dateTime={erasure.isoDate}>{value}</time>,
        },
      ),
      <>
        {byline()}
        <p className={css.outcome}>
          {t("web.knowledgeReview.focusedReview.erasedNote")}
        </p>
      </>,
      recorded.length > 0 && (
        <div className={css.outcomes}>
          {recorded.map(({ id, decision }) => (
            <RecordedOutcome key={id} decision={decision} />
          ))}
        </div>
      ),
    );
  }

  if (!current) return null;
  const evidence = {
    context,
    proposal,
    change: current,
    decisions,
    drafts: ruleDrafts,
    links,
  };
  const changeEvidence = (
    <ChangeEvidence
      {...evidence}
      textKey={changeKeys[current.id]}
      onViewed={markViewed}
    />
  );
  const effectProps = {
    context,
    proposal,
    change: current,
    decisions,
    drafts: ruleDrafts,
    impact: impactFor(current),
    pending: pendingIds.has(current.id),
  };
  const effects = <ChangeEffects {...effectProps} />;

  if (reversing && !decisions[current.id] && !confirmationRule) {
    const entry = reversalEntry;
    const clean = !reversalBlocked;
    return renderPane(
      entryLink(entryTitle),
      <>
        {byline(current)}
        {!clean && (
          <p className={css.outcome}>
            {t("web.knowledgeReview.focusedReview.reversalBlocked")}
          </p>
        )}
        {changeEvidence}
        {effects}
        {!clean && entry && (
          <section
            className={css.evidence}
            aria-label={t("web.knowledgeReview.focusedReview.currentText")}
          >
            <h3>{t("web.knowledgeReview.focusedReview.currentText")}</h3>
            <MarkdownView markdown={entry.body} entries={links} />
          </section>
        )}
      </>,
      <div className={css.outcomes}>
        {current.unapprovable && <UnapprovableRule />}
        {outcome && <OutcomeLine outcome={outcome} />}
        <ActionRow>
          {clean && !current.unapprovable && (
            <ReadFirstButton
              textKey={changeKeys[current.id]}
              size={actionSize}
              variant="primary"
              data-dialog-submit=""
              disabled={decisionLocked}
              onClick={() => {
                if (!isTextRead(changeKeys[current.id])) return;
                if (rule) openStepUp(current);
                else finish(current, { kind: "approved" });
              }}
            >
              {rule
                ? t("web.knowledgeReview.focusedReview.continueToApproval")
                : t("web.knowledgeReview.focusedReview.approve")}
            </ReadFirstButton>
          )}
          {entry && !entry.removed && entryHref && onEntry && (
            <Button
              size={actionSize}
              render={<a href={entryHref} />}
              onClick={(event) => {
                if (!isPlainLinkClick(event)) return;
                event.preventDefault();
                onEntry(current.entryId, {
                  kind: "edit-reversal",
                  proposalId: proposal.id,
                  changeId: current.id,
                });
              }}
            >
              {t("web.knowledgeReview.focusedReview.editEntry")}
            </Button>
          )}
          <Button
            size={actionSize}
            disabled={decisionLocked}
            onClick={() => {
              finish(current, { kind: "declined" });
            }}
          >
            {clean
              ? t("web.knowledgeReview.focusedReview.dismissProposal")
              : t("web.knowledgeReview.focusedReview.dismiss")}
          </Button>
        </ActionRow>
      </div>,
    );
  }

  if (confirmationRule) {
    const stepUp = confirmationRule.stepUp;
    const operation = ruleOperation(confirmationRule, context);
    const confirmationAfter = reviewAfter(
      confirmationRule,
      confirmationDraft,
      context,
    );
    const confirmKey = readFirstKey(
      "rule-confirm",
      revisions.get(confirmationRule.id) ??
        reviewChangeKey(proposal.id, confirmationRule),
      confirmationAfter,
      impact?.text ?? "",
      JSON.stringify(confirmationRule.effects),
    );
    const handoff =
      stepUp &&
      isReleased("step_up", navigation.released) &&
      allowedRouteHref(base, navigation, stepUp.href, [
        "request_link",
        "goal_link",
        "step_up_link",
      ]);
    const confirm =
      (!stepUp || handoff) &&
      (handoff ? (
        <Button
          size={actionSize}
          variant="primary"
          disabled={
            decisionsSuspended || !impact || Boolean(impact.restriction)
          }
          data-agent-confirm={`${operation}-rule`}
          render={<a href={handoff} />}
          onClick={(event) => {
            if (!impact || impact.restriction) return;
            followRouteLink(event, handoff, navigation.onNavigate);
          }}
        >
          {t("web.knowledgeReview.focusedReview.approveRule")}
        </Button>
      ) : (
        <ReadFirstButton
          textKey={confirmKey}
          size={actionSize}
          variant="primary"
          disabled={decisionLocked || !impact || Boolean(impact.restriction)}
          data-agent-confirm={`${operation}-rule`}
          onClick={() => {
            if (!impact || impact.restriction || !isTextRead(confirmKey))
              return;
            closeStepUp();
            finish(confirmationRule, {
              kind: "approved",
              ...confirmationDraft,
            });
          }}
        >
          {t("web.knowledgeReview.focusedReview.approveRule")}
        </ReadFirstButton>
      ));
    const cancel = (
      <Button size={actionSize} variant="secondary" onClick={closeStepUp}>
        {t("web.knowledgeReview.focusedReview.backToRuleChange")}
      </Button>
    );
    return renderPane(
      t("web.knowledgeReview.focusedReview.approveRuleChange"),
      <>
        {byline(confirmationRule)}
        <RuleConfirmation
          rule={confirmationRule}
          after={confirmationAfter}
          entries={links}
          impact={impact}
          context={context}
          snapshot={
            ruleSnapshot && {
              ...ruleSnapshot,
              proposal: proposal.id,
              agent: { name: proposal.agent, harness: proposal.harness },
            }
          }
        />
        <TextEnd textKey={confirmKey} />
      </>,
      <ActionRow>
        {cancel}
        {confirm}
      </ActionRow>,
    );
  }

  const notices = (
    <>
      {current.edited && pendingIds.has(current.id) && (
        <Notice tone="info" role="status">
          {t("web.knowledge.reviewActions.heldEdit")}
        </Notice>
      )}
      {!held && revisedSince && pending.length > 0 && (
        <p className={css.outcome}>
          {t.rich("web.knowledgeReview.focusedReview.revisedAt", {
            when: () => <RelativeTime dateTime={revisedSince} />,
          })}
        </p>
      )}
      {!held && proposal.condition === "revised" && (
        <p className={css.outcome} role="status">
          {t("web.knowledgeReview.focusedReview.revisedNotice", {
            approvable: approvable ? "yes" : "no",
          })}
        </p>
      )}
      {proposal.leftToAdmin && pending.length > 0 && (
        <p className={css.outcome}>
          {t("web.knowledgeReview.focusedReview.leftToAdminNotice", {
            mine: proposal.mine === "person" ? "person" : "agent",
          })}
        </p>
      )}
    </>
  );
  const quoted = (reason?: string) =>
    reason ? (
      <p className={css.rationale} dir="auto">
        <q>{reason}</q>
      </p>
    ) : null;
  const why = current.rationale || proposal.rationale;
  const plain = current.kind === "new" || current.kind === "remove";
  const wholeEntry = (
    <WholeEntry
      {...evidence}
      phone={phone}
      label={
        !phone
          ? t("web.knowledgeReview.change.wholeEntry")
          : plain
            ? t("web.knowledgeReview.change.why")
            : t("web.knowledgeReview.change.whyWholeEntry")
      }
      why={phone ? quoted(why) : undefined}
      defaultOpen={opening.preview}
      effects={
        phone ? <ChangeEffects {...effectProps} part="behind" /> : undefined
      }
    />
  );
  const hasWholeEntry = phone ? Boolean(why) || !plain : !plain;

  if (decidedElsewhere) {
    const { settlement, withdrawal } = proposal;
    const revision = summaryRevision(current);
    const beforeTag = (value: ReactNode) => <del dir="auto">{value}</del>;
    const afterTag = (value: ReactNode) => <ins dir="auto">{value}</ins>;
    const recorded = decisions[current.id];
    const changeAction = !single ? renderChangeAction?.(current) : undefined;
    return renderPane(
      entryLink(entryTitle),
      <>
        {byline(current)}
        <p className={css.who}>
          {withdrawal ? (
            t("web.knowledgeReview.focusedReview.withdrawn")
          ) : settlement ? (
            <>
              <Avatar size="sm" aria-hidden>
                <AvatarFallback>{settlement.initials}</AvatarFallback>
              </Avatar>
              <span>
                {t.rich("web.knowledgeReview.focusedReview.approvedThis", {
                  name: settlement.name,
                  person: (name) => <bdi>{name}</bdi>,
                })}{" "}
                <time dateTime={settlement.isoDate}>{settlement.date}</time>
              </span>
            </>
          ) : (
            t("web.knowledgeReview.focusedReview.alreadyDecided")
          )}
        </p>
        {withdrawal && (
          <p className={css.outcome} role="status">
            <WithdrawnOutcome withdrawal={withdrawal} />
          </p>
        )}
        {withdrawal && (
          <WithdrawnMeta className={css.meta} withdrawal={withdrawal} />
        )}
        {current.takenBackBy ? (
          <p className={css.outcome}>
            {notMeWords.takenBackBy(current.takenBackBy)}
          </p>
        ) : (
          recorded && <RecordedOutcome decision={recorded} />
        )}
        {revision && (
          <p className={css.meta}>
            {revision.after
              ? revision.before
                ? t.rich("web.knowledgeReview.focusedReview.summaryChange", {
                    before: revision.before,
                    after: revision.after,
                    beforeTag,
                    afterTag,
                  })
                : t.rich("web.knowledgeReview.focusedReview.summaryAdded", {
                    after: revision.after,
                    afterTag,
                  })
              : t.rich("web.knowledgeReview.focusedReview.summaryRemoved", {
                  before: revision.before,
                  beforeTag,
                })}
          </p>
        )}
        {current.after ? (
          <MarkdownView
            markdown={current.after}
            entries={links}
            variant="review"
            headingLevel={3}
          />
        ) : current.kind === "remove" ? (
          <p className={css.meta}>
            {t("web.knowledgeReview.focusedReview.proposedRemoval", {
              title: isolate(current.title),
            })}
          </p>
        ) : null}
        {quoted(why)}
        {changeAction && (
          <div className={css.changeEraseAction}>{changeAction}</div>
        )}
      </>,
      readOnlyDecline && formChange && (
        <ReviewChangeActions change={formChange} {...actions} />
      ),
    );
  }

  if (phone && phoneEnd) {
    return renderPane(
      viewedCount === reviewable.length && !firstUnread
        ? t("web.knowledgeReview.queue.allSeen")
        : t("web.knowledgeReview.queue.seen", {
            seen: format.number(viewedCount),
            total: format.number(reviewable.length),
          }),
      <>
        {pending.length === 0 && <p className={css.outcome}>{batchReceipt}</p>}
        <ul className={css.seenList}>
          {changes.map((change) => (
            <li key={change.id}>
              <button
                type="button"
                onClick={() => {
                  revealChange(change.id);
                }}
              >
                <FileText
                  aria-hidden="true"
                  data-new={change.kind === "new" ? "" : undefined}
                />
                <bdi>{change.title}</bdi>
                <span data-kind="">
                  {statusFor(change) && decisions[change.id]
                    ? statusFor(change)
                    : t("web.knowledgeReview.queue.kind", {
                        kind: change.kind,
                      })}
                </span>
              </button>
            </li>
          ))}
        </ul>
        {outcome && <OutcomeLine outcome={outcome} />}
      </>,
      viewer ? (
        viewerFoot
      ) : !ownParty && pending.length > 0 ? (
        <div className={css.phoneStack}>
          {approveAll && (
            <>
              <ReadFirstButton
                textKey={firstUnread ? changeKeys[firstUnread.id] : undefined}
                needsRest={Boolean(firstUnread)}
                variant="primary"
                size="touch"
                disabled={decisionLocked || (!firstUnread && !batchReady)}
                onShowRest={() => {
                  if (firstUnread) revealChange(firstUnread.id);
                }}
                onClick={submitBatch}
              >
                {approvalLabel}
              </ReadFirstButton>
              {!batchReady && !firstUnread && (
                <p className={css.outcome}>
                  {t("web.knowledgeReview.focusedReview.viewEveryChange")}
                </p>
              )}
            </>
          )}
          <Button
            size="touch"
            variant={approveAll ? "secondary" : "primary"}
            onClick={() => {
              const first = pending[0];
              if (first) revealChange(first.id);
            }}
          >
            {t("web.knowledgeReview.queue.decideOne")}
          </Button>
        </div>
      ) : undefined,
      { compact: true },
    );
  }

  const staleHere =
    current.stale && !current.withdrawn && !decisions[current.id];
  const written = (
    <StaleWritten
      {...evidence}
      person={proposal.mine === "person"}
      agent={proposal.agent}
      phone={phone}
      why={phone ? quoted(why) : undefined}
    />
  );
  const changeAction = !single ? renderChangeAction?.(current) : undefined;
  return renderPane(
    entryLink(entryTitle),
    <>
      {pending.length === 0 && changes.length > 1 && (
        <p className={css.outcome} role="status">
          {batchReceipt}
        </p>
      )}
      {byline(current)}
      {!phone && quoted(why)}
      {notices}
      {staleHere ? (
        <StaleNotice
          change={current}
          person={proposal.mine === "person"}
          agent={proposal.agent}
        />
      ) : (
        <>
          {changeEvidence}
          {phone && hasWholeEntry ? (
            <ChangeEffects {...effectProps} part="sight" />
          ) : (
            (phone || hasWholeEntry) && effects
          )}
        </>
      )}
    </>,
    <>
      {outcome && <OutcomeLine outcome={outcome} />}
      {changeFoot(current)}
      {changeAction && (
        <div className={css.changeEraseAction}>{changeAction}</div>
      )}
      {!phone &&
        batchSlot &&
        approveAll &&
        batchReady &&
        pending.length > 1 &&
        createPortal(
          <Button variant="secondary" size="page-action" onClick={submitBatch}>
            {t("web.knowledgeReview.queue.approveAll", {
              count: format.number(pending.length),
            })}
          </Button>,
          batchSlot,
        )}
      {!onSelectChange &&
        !phone &&
        changes.length > 1 &&
        pending.length > 1 &&
        approveAll &&
        batchReady && (
          <Button
            ref={focusReady}
            size={actionSize}
            variant="secondary"
            onClick={submitBatch}
          >
            {approvalLabel}
          </Button>
        )}
    </>,
    staleHere
      ? phone
        ? { below: written }
        : { aside: written }
      : phone
        ? hasWholeEntry
          ? { below: wholeEntry }
          : {}
        : { aside: hasWholeEntry ? wholeEntry : effects },
  );
}
