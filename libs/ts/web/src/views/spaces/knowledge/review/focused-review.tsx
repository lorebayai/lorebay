"use client";

import { erasedKnowledgeName } from "../../../../tables/request-name";

import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  AccordionTrigger,
} from "@lorebay/ui/accordion";
import { ActorMark } from "@lorebay/ui/actor-mark";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import { Button } from "@lorebay/ui/button";
import {
  isTextRead,
  ReadFirstButton,
  readFirstKey,
  showRest,
  TextEnd,
  useTextRead,
} from "@lorebay/ui/read-first";
import { CapabilityLine } from "@lorebay/ui/capability-line";
import { Cover } from "@lorebay/ui/cover";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Link } from "@lorebay/ui/link";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { LtrValue } from "@lorebay/ui/ltr-value";
import { Notice } from "@lorebay/ui/notice";
import { observeBlockScrollEdges } from "@lorebay/ui/scroll-edges";
import { RelativeTime } from "@lorebay/ui/relative-time";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { ProvenanceLine } from "@lorebay/ui/provenance-line";
import { Tag } from "@lorebay/ui/tag";
import { ArrowLeft, Eye, MessageSquare } from "lucide-react";
import {
  Fragment,
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";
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
import { PageListState } from "../../../../shell/state-view";
import { keepTogether } from "../../space-words";
import {
  CommentsPanel,
  commentLauncher,
  type RecordComments,
} from "../../comments/comments-panel";
import { ChangeActions } from "../../requests/waiting-on-you/knowledge-review";
import { ActionRow } from "../../requests/waiting-on-you/action-row";
import { useNotMeMessages } from "../../requests/take-back-dialog";
import { folderHue, knowledgeLinks } from "../library/model";
import {
  knowledgeReceipt,
  knowledgeReceiptValues,
} from "../../requests/knowledge-batch-receipt";
import { actInText } from "./change-to-decide";
import { emptyReason } from "../../requests/waiting-on-you/decision-reason";
import css from "./focused-review.module.css";
import {
  ReviewChangeActions,
  type TakeBackChange,
  UnapprovableRule,
  type FormDraft,
  type FormMode,
} from "./review-change-actions";
import { WithdrawnMeta, WithdrawnOutcome } from "./review-withdrawn";
import { ChangeEvidence, type DiffLayout } from "./review-evidence";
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
  type StartReviewNotMe,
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

function ApprovalRelay({
  relay,
  phone,
  closingApproval = false,
  startNotMe,
}: {
  relay: NonNullable<Proposal["approvalRelay"]>;
  phone: boolean;
  closingApproval?: boolean;
  startNotMe?: StartReviewNotMe;
}) {
  const t = useTranslations();
  const words = useNotMeMessages();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string>();
  const target = relay.notMe;
  return (
    <div className={css.outcomes}>
      <ProvenanceLine
        segments={[
          ...(closingApproval
            ? [
                {
                  kind: "text" as const,
                  text: t("web.knowledgeReview.focusedReview.closingApproval"),
                },
              ]
            : []),
          { kind: "channel", text: relay.channel },
          ...(relay.takenBackBy !== undefined
            ? [
                {
                  kind: "text" as const,
                  text: words.takenBackBy(relay.takenBackBy),
                },
              ]
            : []),
          ...(relay.quote
            ? [
                {
                  kind: "text" as const,
                  text: words.said(relay.sponsor, relay.quote),
                },
              ]
            : []),
        ]}
      />
      {target && startNotMe && (
        <div className={phone ? css.phoneStack : css.outcome}>
          <Button
            data-confirm="review-not-me"
            size={phone ? "touch" : "sm"}
            variant="ghost"
            loading={pending}
            onClick={async () => {
              setFailure(undefined);
              setPending(true);
              setFailure(await startNotMe(target));
              setPending(false);
            }}
          >
            {words.notMe}
          </Button>
        </div>
      )}
      {failure && (
        <OutcomeLine outcome={{ kind: "failed", message: failure }} />
      )}
    </div>
  );
}

function ChangeRowLabel({
  change,
  status,
}: {
  change: Change;
  status?: string;
}) {
  const t = useTranslations();
  const kind =
    change.kind === "edit"
      ? undefined
      : t("web.knowledgeReview.focusedReview.changeKind", {
          kind: change.kind,
        });
  const detail = [status, kind].filter(Boolean).join(" · ");
  return (
    <span className={css.changeTitle}>
      <span>{change.title}</span>
      {detail && <span className={css.kind}>{detail}</span>}
    </span>
  );
}

export function FocusedReview({
  proposal: latestProposal,
  decisions: allDecisions,
  opening,
  context,
  onViewedChange,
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
  paneRef,
  comments: recordComments,
  editOnApprove = true,
  approveAll = true,
  outcome,
  writesClosed = false,
  onDeclineDraftChange,
}: {
  proposal: Proposal;
  decisions: Decisions;
  context: ReviewContext;
  opening: ReviewOpening;
  onViewedChange?: (viewed: readonly string[]) => void;
  phone: boolean;
  onDecision: (id: string, decision: Decision) => void;
  onApproveAll: (decisions: Decisions) => void;
  onTakeBack?: TakeBackChange;
  onNotMe?: StartReviewNotMe;
  onEntry?: (id: string, intent?: ReviewEntryIntent) => void;
  onBack?: () => void;
  backHref?: string;
  focusOnOpen: boolean;
  ruleSnapshot?: Omit<RuleConfirmationSnapshot, "proposal" | "agent">;
  completedAction?: ReactNode;
  paneRef?: Ref<HTMLElement>;
  comments?: RecordComments;
  editOnApprove?: boolean;
  approveAll?: boolean;
  outcome?: WriteOutcome;
  writesClosed?: boolean;
  onDeclineDraftChange?: (written: boolean) => void;
}) {
  const t = useTranslations();
  const notMeWords = useNotMeMessages();
  const format = useFormats();
  const revisionsOf = (of: Proposal) => of.changes.map(changeRevision).join();
  // An entry edit keeps the revision and can leave a move's words alone; only the hash moves.
  const texts = (of: Proposal) =>
    JSON.stringify(
      of.changes.map((change) => [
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
  const comments =
    !proposal.erasure &&
    !proposal.erasedAt &&
    !proposal.changes.every((change) => change.erasure) &&
    isReleased("comments", navigation.released)
      ? recordComments
      : undefined;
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
  const { reviewer, space: crew } = context;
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
  const [open, setOpen] = useState(
    !phone && opening.collapsed ? "" : (changes[0]?.id ?? ""),
  );
  const layout: DiffLayout = "inline";
  const [confirmation, setConfirmation] = useState<string | null>(
    opening.confirmation && first && ruleIds.has(first.id)
      ? (revisions.get(first.id) ?? null)
      : null,
  );
  const availableKeys = new Set(revisions.values());
  if (confirmation !== null && !availableKeys.has(confirmation))
    setConfirmation(null);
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
  useLayoutEffect(() => {
    if (!phone && paneBody.current)
      return observeBlockScrollEdges(paneBody.current);
  }, [phone, proposal.id]);
  const itemTriggers = useRef(new Map<string, HTMLButtonElement>());
  const editTrigger = useRef<HTMLButtonElement>(null);
  const declineTrigger = useRef<HTMLButtonElement>(null);
  const restoreForm = useRef<FormMode | null>(null);
  const focusNext = useRef(focusOnOpen);
  const focusReady = useRef<HTMLButtonElement>(null);
  const lastFocus = useRef<string | null>(null);
  const [commentsOpen, setCommentsShown] = useState(false);
  const commentsButton = useRef<HTMLButtonElement>(null);
  const restoreComments = useRef(false);
  const sheetFoot = useRef<HTMLDivElement>(null);
  const sheetReturn = useRef<"launcher" | "heading">("launcher");
  const settleFocus = useRef<"sheet" | "heading" | null>(null);
  const paneFoot = useRef<HTMLElement>(null);
  const commentsSheet = phone && commentsOpen && comments;
  const single = changes.length === 1;
  const rule = single ? ruleChanges[0] : undefined;
  const current = single ? changes[0] : undefined;
  const phoneIndex = Math.max(
    0,
    changes.findIndex(({ id }) => id === open),
  );
  const phoneChange = changes[phoneIndex];
  const formChange = phone
    ? phoneChange
    : changes.find(({ id }) => id === open);
  // An out-of-date change takes no approval, so only its decline form needs a key.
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
  const decidedElsewhere = proposal.condition === "decided";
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
  const activeReadKey = current
    ? changeKeys[current.id]
    : phone && phoneChange
      ? changeKeys[phoneChange.id]
      : changeKeys[open];
  useTextRead(activeReadKey);
  const firstUnread = pending.find(
    (change) => !isTextRead(changeKeys[change.id]),
  );
  const viewedCount = reviewable.filter(({ id }) => isViewed(id)).length;
  const hasPendingRule = pending.some(({ id }) => ruleIds.has(id));
  const hasPendingUnapprovable = pending.some((change) => change.unapprovable);
  const approvable = changes.some((change) => !change.unapprovable);
  const batchReady =
    !held &&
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
  const settled = Object.fromEntries(
    reviewable.flatMap(({ id, takenBackBy }) => {
      const decision = decisions[id];
      return decision && !takenBackBy
        ? [
            [
              id,
              {
                verb:
                  decision.kind === "approved"
                    ? ("Approved" as const)
                    : ("Declined" as const),
                reason: decision.reason ?? "",
              },
            ],
          ]
        : [];
    }),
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
      decisionAllowed: !held && !writesClosed && !viewer && !decidedElsewhere,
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
    if (lastFocus.current === null || form === "decline") return;
    const id = lastFocus.current;
    lastFocus.current = null;
    if (focusReady.current && batchReady) {
      focusReady.current.focus();
    } else {
      (itemTriggers.current.get(id) ?? activeHeading.current)?.focus();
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

  useLayoutEffect(() => {
    // The pane can end below the fold; the review actions stay in view beside the thread.
    if (commentsOpen && !phone)
      paneFoot.current?.scrollIntoView({ block: "nearest" });
  }, [commentsOpen, phone]);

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
    setCommentsShown(open);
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
    if (phone) {
      focusNext.current = true;
      setPhoneEnd(false);
    }
    setOpen(id);
    requestAnimationFrame(() => {
      const trigger = itemTriggers.current.get(id);
      trigger?.focus({ preventScroll: true });
      trigger?.scrollIntoView({ block: phone ? "start" : "nearest" });
    });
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
      !phone && !single && pending.find(({ id }) => id !== change.id);
    if (commentsSheet) settleFocus.current = "sheet";
    else if (following && !commentsOpen) revealChange(following.id);
    else lastFocus.current = change.id;
    onDecision(change.id, { ...decision, revision: changeRevision(change) });
  }

  function nextChange() {
    const next =
      pending.find((change) => !isTextRead(changeKeys[change.id])) ??
      pending.find(({ id }) => !isViewed(id)) ??
      pending.find(({ id }) => ruleIds.has(id)) ??
      pending.find(({ id }) => id !== open) ??
      pending[0];
    if (!next) return;
    revealChange(next.id);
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
    held,
    decisions,
    phone,
    single,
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
    approveAll,
    editTrigger,
    declineTrigger,
    isViewed,
    onOpenForm: openForm,
    onDraftChange: ({ decline = emptyReason, ...next }: FormDraft) => {
      setFormDraft(next);
      setReason(decline);
    },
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
    onMarkViewed: (id: string) => {
      const revision = revisions.get(id);
      if (revision === undefined) return;
      lastFocus.current = id;
      markViewed(id, revision);
    },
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
    ref: (node: HTMLHeadingElement | null) => {
      activeHeading.current = node;
    },
    tabIndex: -1,
    "data-review-heading": "",
    onKeyDown: (event: KeyboardEvent<HTMLHeadingElement>) => {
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

  function renderPane(body: ReactNode, foot?: ReactNode, cover?: ReactNode) {
    const completed =
      !proposal.erasure &&
      pending.length === 0 &&
      stale.length === 0 &&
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
        {completed}
      </>
    );
    const pane = (
      <section
        className={css.review}
        ref={paneRef}
        data-phone={phone || undefined}
        aria-label={paneName}
        aria-labelledby={paneName || phone ? undefined : headingId}
      >
        {cover}
        <div
          className={css.paneBody}
          ref={paneBody}
          tabIndex={phone ? 0 : undefined}
          role={phone ? "region" : undefined}
          aria-label={
            phone
              ? t("web.knowledgeReview.focusedReview.proposalDetails")
              : undefined
          }
          data-pinned={pinned && !commentsSheet ? "" : undefined}
        >
          {body}
        </div>
        {pinned && !commentsSheet && (
          <footer ref={paneFoot} className={css.cardFoot}>
            <div className={css.footScroll}>{pinned}</div>
          </footer>
        )}
      </section>
    );
    if (!phone) return pane;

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
          {!cover && (
            <div className={css.phoneHead}>
              {backAllowed && (
                <Button
                  className={css.phoneBack}
                  size="touch"
                  variant="ghost"
                  leadingIcon={ArrowLeft}
                  render={back ? <a href={back} /> : undefined}
                  onClick={(event) => {
                    if (back)
                      followRouteLink(event, back, navigation.onNavigate);
                    else onBack?.();
                  }}
                >
                  {t("web.knowledgeReview.focusedReview.backToReview")}
                </Button>
              )}
            </div>
          )}
          {pane}
          <OverlayPresence
            selection={commentsSheet || undefined}
            selectionKey={
              commentsSheet
                ? viewStateKey(
                    commentsSheet.namespaceId,
                    commentsSheet.recordId,
                  )
                : undefined
            }
            canShow={(record) =>
              !proposal.erasure &&
              record.namespaceId === comments?.namespaceId &&
              record.recordId === comments.recordId
            }
          >
            {(_, lifecycle) =>
              comments && (
                <CommentsPanel
                  {...lifecycle}
                  record={comments}
                  layout="proposal"
                  phone
                  footer={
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
              )
            }
          </OverlayPresence>
        </DialogContent>
      </Dialog>
    );
  }

  const entryId = changes[0]?.entryId;
  const entryHref =
    entryId &&
    allowedRouteHref(
      base,
      navigation,
      context.entryHref?.(entryId),
      "knowledge",
    );
  const spaceHref = allowedRouteHref(base, navigation, crew.href, "space");
  const survivingEntry =
    proposal.erasure && entryHref
      ? context.entries.find(
          (entry) => entry.id === entryId && !entry.removed && !entry.proposed,
        )
      : undefined;
  const entryTitle = proposal.erasure
    ? survivingEntry?.name
    : changes.length === 0 && proposal.erasedAt
      ? proposal.id
      : (reversalEntry?.name ?? proposal.title);
  const requestMeta = (
    <div className={css.requestMeta}>
      {rule && (
        <Tag icon={Eye}>
          {t("web.knowledgeReview.focusedReview.ruleChange")}
        </Tag>
      )}
      <span>{proposal.age}</span>
    </div>
  );
  const spaceLink = (name: ReactNode) =>
    spaceHref ? (
      <Link
        href={spaceHref}
        onClick={(event) => {
          followRouteLink(event, spaceHref, navigation.onNavigate);
        }}
      >
        {name}
      </Link>
    ) : (
      name
    );
  const entryLink = (name: ReactNode) =>
    entryId && entryHref ? (
      <Link
        href={entryHref}
        onClick={(event) => {
          if (onEntry && isPlainLinkClick(event)) {
            event.preventDefault();
            onEntry(entryId);
          } else followRouteLink(event, entryHref, navigation.onNavigate);
        }}
      >
        {name}
      </Link>
    ) : (
      <span>{name}</span>
    );
  const reference = (
    <div className={css.reference}>
      {spaceLink(crew.name)}
      {entryTitle && (
        <>
          <span aria-hidden="true">·</span>
          {entryLink(entryTitle)}
        </>
      )}
    </div>
  );
  const byline = (
    <span className={css.byline}>
      {proposal.person && !reversing ? (
        <ActorMark actor={{ kind: "person", ...proposal.person }} />
      ) : (
        <>
          {reversing ? (
            t("web.knowledgeReview.focusedReview.brandByRule", {
              brand: t("brand"),
            })
          ) : (
            <AgentMark
              name={proposal.agent}
              bareName={proposal.bareAgentName}
              harness={proposal.harness}
            />
          )}
          {reversing && (
            <>
              {" "}
              {t.rich("web.knowledgeReview.focusedReview.forSponsor", {
                sponsor: proposal.sponsor,
                person: (name) => <bdi>{name}</bdi>,
              })}
            </>
          )}
        </>
      )}
    </span>
  );
  const kindLineFor = (change: Change) => {
    const isRule = ruleIds.has(change.id);
    const isNewRule = change.kind === "new" && isRule;
    const act =
      change.kind === "new"
        ? "new"
        : change.kind === "remove"
          ? "removal"
          : isRule
            ? "rule"
            : change.kind === "move"
              ? "move"
              : "change";
    return actInText(t, act, crew.name, {
      newRule: isNewRule,
      link: (name) => spaceLink(<bdi>{name}</bdi>),
    });
  };
  /** Who asks, for whom and when; a view without a band line also links the space. */
  const secondLine = (showSpace = false) => (
    <p className={css.second}>
      {showSpace && (
        <>
          {spaceLink(<bdi>{crew.name}</bdi>)}
          {keepTogether(" · ")}
        </>
      )}
      {byline}
      {keepTogether(" · ")}
      <LtrValue>{proposal.age}</LtrValue>
    </p>
  );
  const commentsLauncher = comments && (
    <Button
      ref={commentsButton}
      className={css.commentLauncher}
      variant="ghost"
      size={actionSize}
      leadingIcon={MessageSquare}
      aria-expanded={phone ? undefined : commentsOpen}
      aria-haspopup={phone ? "dialog" : undefined}
      onClick={() => {
        sheetReturn.current = "launcher";
        if (phone || !commentsOpen) showComments(true);
        else closeComments();
      }}
    >
      {commentLauncher(t, comments)}
    </Button>
  );
  const commentsPanel = comments && commentsOpen && !phone && (
    <CommentsPanel
      record={comments}
      layout="proposal"
      phone={false}
      autoFocus
      onClose={closeComments}
    />
  );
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
    const shownInRelay =
      relay &&
      proposal.approvalRelay?.changeId === change.id &&
      proposal.approvalRelay.takenBackBy === change.takenBackBy;
    return change.takenBackBy && !shownInRelay ? (
      <div className={css.outcomes}>
        <ProvenanceLine
          segments={[
            { kind: "text", text: notMeWords.takenBackBy(change.takenBackBy) },
          ]}
        />
        {foot}
      </div>
    ) : (
      foot
    );
  }

  function changeActions(change: Change) {
    if (change.takenBackBy && decisions[change.id])
      return proposal.approvalRelay?.changeId === change.id ? relay : undefined;
    const textKey = changeKeys[change.id];
    if (relay && (single || proposal.approvalRelay?.changeId === change.id)) {
      return (
        <div className={css.outcomes}>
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
          {relay}
        </div>
      );
    }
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
    return renderPane(
      <div className={css.emptyPane}>
        <PageListState
          title={erasedKnowledgeName(t, proposal.erasedAt)}
          line={t("web.knowledgeReview.focusedReview.erasedNote")}
          action={
            backAllowed
              ? {
                  label: t("web.knowledgeReview.focusedReview.backToReview"),
                  onClick: leaveReview,
                }
              : undefined
          }
        />
      </div>,
    );
  }

  if (proposal.erasure) {
    const { erasure } = proposal;
    const recorded = changes.flatMap(({ id }) => {
      const decision = decisions[id];
      return decision ? [{ id, decision }] : [];
    });
    return renderPane(
      <div className={css.emptyPane}>
        <PageListState
          title={
            <span
              id={headingProps.id}
              ref={(node: HTMLSpanElement | null) => {
                activeHeading.current = node;
              }}
              tabIndex={-1}
              data-review-heading=""
              className={css.erasedHeading}
              onKeyDown={(event) => {
                if (
                  event.key !== "ArrowLeft" ||
                  event.target !== event.currentTarget
                )
                  return;
                event.preventDefault();
                if (confirmation) closeStepUp();
                else if (backAllowed) leaveReview();
              }}
            >
              {t.rich(
                erasure.name
                  ? "web.knowledgeReview.focusedReview.erasedTitle"
                  : "web.knowledgeReview.focusedReview.erasedTitleUnknown",
                {
                  name: erasure.name ?? "",
                  date: erasure.date,
                  person: (name) => <bdi>{name}</bdi>,
                  when: (value) => (
                    <time dateTime={erasure.isoDate}>{value}</time>
                  ),
                },
              )}
            </span>
          }
          line={t("web.knowledgeReview.focusedReview.erasedNote")}
          action={
            backAllowed
              ? {
                  label: t("web.knowledgeReview.focusedReview.backToReview"),
                  onClick: leaveReview,
                }
              : undefined
          }
        />
        {recorded.length > 0 && (
          <div className={css.erasedOutcomes}>
            {recorded.map(({ id, decision }) => (
              <RecordedOutcome key={id} decision={decision} />
            ))}
          </div>
        )}
      </div>,
    );
  }

  if (reversing && first && !decisions[first.id] && !confirmationRule) {
    const entry = reversalEntry;
    const clean = !reversalBlocked;
    return renderPane(
      <>
        <header className={css.requestHead}>
          <Heading {...headingProps}>{proposal.title}</Heading>
          {secondLine()}
          {!clean && (
            <p className={css.outcome}>
              {t("web.knowledgeReview.focusedReview.reversalBlocked")}
            </p>
          )}
        </header>
        <ChangeEvidence
          proposal={proposal}
          change={first}
          kindLine={kindLineFor(first)}
          impact={impactFor(first)}
          pending={pendingIds.has(first.id)}
          textKey={changeKeys[first.id]}
          markRule
          context={context}
          layout={layout}
          decisions={decisions}
          drafts={ruleDrafts}
          links={links}
          onViewed={markViewed}
          titleLevel={2}
        />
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
        {first.unapprovable && <UnapprovableRule />}
        <ActionRow>
          {clean && !first.unapprovable && (
            <ReadFirstButton
              textKey={changeKeys[first.id]}
              size={actionSize}
              variant="primary"
              data-dialog-submit=""
              disabled={held}
              onClick={() => {
                if (!isTextRead(changeKeys[first.id])) return;
                if (rule) openStepUp(first);
                else finish(first, { kind: "approved" });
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
                onEntry(first.entryId, {
                  kind: "edit-reversal",
                  proposalId: proposal.id,
                  changeId: first.id,
                });
              }}
            >
              {t("web.knowledgeReview.focusedReview.editEntry")}
            </Button>
          )}
          <Button
            size={actionSize}
            disabled={held}
            onClick={() => {
              finish(first, { kind: "declined" });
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
          disabled={!impact || Boolean(impact.restriction)}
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
          disabled={held || !impact || Boolean(impact.restriction)}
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
      <>
        <header className={css.requestHead}>
          {requestMeta}
          {reference}
          {byline}
          <Heading {...headingProps}>
            {t("web.knowledgeReview.focusedReview.approveRuleChange")}
          </Heading>
        </header>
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
      <p className={css.rationale}>
        <q>{reason}</q>
      </p>
    ) : null;
  const rationale = quoted(proposal.rationale);
  const whyOf = (change: Change) =>
    change.rationale || proposal.rationale || undefined;
  const closingApproval = !single && !proposal.approvalRelay?.changeId;
  const relay = proposal.approvalRelay && (
    <ApprovalRelay
      key={viewStateKey(
        proposal.approvalRelay.channel,
        proposal.approvalRelay.sponsor,
        proposal.approvalRelay.quote,
      )}
      relay={proposal.approvalRelay}
      phone={phone}
      closingApproval={closingApproval}
      startNotMe={onNotMe}
    />
  );
  const header = (
    <header className={css.requestHead}>
      {phone && (
        <Heading {...headingProps}>
          {pending.length === 0
            ? words
            : single
              ? entryLink(entryTitle)
              : proposal.title}
        </Heading>
      )}
      {(phone || stale.length === 0) && pending.length === 0 && (
        <p>{single ? entryTitle : proposal.title}</p>
      )}
      {secondLine(!single || Boolean(commentsPanel))}
      {closingApproval && relay}
      {notices}
      {outcome && <OutcomeLine outcome={outcome} />}
      {!single && rationale}
      {phone && (!single || pending.length === 0) && commentsLauncher}
    </header>
  );
  const coverHue = folderHue(proposal.folder || context.folderName);
  const coverTitleText =
    stale.length > 0 && pending.length === 0
      ? (entryTitle ?? proposal.title)
      : pending.length === 0
        ? words
        : single
          ? (entryTitle ?? proposal.title)
          : proposal.title;
  const coverHead = !phone ? (
    <Cover
      title={coverTitleText}
      titleNode={
        <Heading {...headingProps} className={css.coverHeading}>
          {stale.length > 0 && pending.length === 0
            ? entryLink(entryTitle ?? proposal.title)
            : pending.length === 0
              ? words
              : single
                ? entryLink(entryTitle)
                : proposal.title}
        </Heading>
      }
      hue={coverHue}
      variant="entry"
    >
      {(!single || pending.length === 0) && commentsLauncher && (
        <div className={css.coverTools}>{commentsLauncher}</div>
      )}
    </Cover>
  ) : undefined;

  if (decidedElsewhere) {
    const settlement = proposal.settlement;
    const withdrawal = proposal.withdrawal;
    const outcome = settlement ? (
      <>
        <Avatar size="sm" aria-hidden="true">
          <AvatarFallback>{settlement.initials}</AvatarFallback>
        </Avatar>
        <span>
          {t.rich("web.knowledgeReview.focusedReview.approvedThis", {
            name: settlement.name,
            person: (name) => <bdi>{name}</bdi>,
          })}
        </span>
      </>
    ) : (
      t("web.knowledgeReview.focusedReview.alreadyDecided")
    );
    return renderPane(
      <>
        <header className={css.requestHead}>
          {requestMeta}
          {reference}
          {byline}
          <Heading {...headingProps} className={css.decisionTitle}>
            {withdrawal
              ? t("web.knowledgeReview.focusedReview.withdrawn")
              : phone && single
                ? t("web.knowledgeReview.focusedReview.reviewComplete")
                : outcome}
          </Heading>
          {!withdrawal && phone && single && (
            <p className={css.decisionTitle}>{outcome}</p>
          )}
          {withdrawal && (
            <p className={css.outcome} role="status">
              <WithdrawnOutcome withdrawal={withdrawal} />
            </p>
          )}
          {withdrawal ? (
            <WithdrawnMeta withdrawal={withdrawal} className={css.meta} />
          ) : (
            settlement && (
              <time className={css.meta} dateTime={settlement.isoDate}>
                {settlement.date}
              </time>
            )
          )}
          {commentsLauncher}
        </header>
        {commentsPanel || (
          <>
            {changes.map((change) => {
              const summary = summaryRevision(change);
              const decision = decisions[change.id];
              return (
                <Fragment key={change.id}>
                  {withdrawal && (
                    <div>
                      {!single && <strong dir="auto">{change.title}</strong>}
                      {change.takenBackBy ? (
                        <p className={css.outcome}>
                          {notMeWords.takenBackBy(change.takenBackBy)}
                        </p>
                      ) : decision ? (
                        <RecordedOutcome decision={decision} />
                      ) : (
                        <p className={css.outcome}>
                          {statusFor(change) ??
                            t("web.knowledge.status", { status: "withdrawn" })}
                        </p>
                      )}
                    </div>
                  )}
                  {summary && (
                    <p className={css.meta}>
                      {summary.after
                        ? summary.before
                          ? t.rich(
                              "web.knowledgeReview.focusedReview.summaryChange",
                              {
                                before: summary.before,
                                after: summary.after,
                                beforeTag: (v) => <bdi>{v}</bdi>,
                                afterTag: (v) => <bdi>{v}</bdi>,
                              },
                            )
                          : t.rich(
                              "web.knowledgeReview.focusedReview.summaryAdded",
                              {
                                after: summary.after,
                                afterTag: (v) => <bdi>{v}</bdi>,
                              },
                            )
                        : t.rich(
                            "web.knowledgeReview.focusedReview.summaryRemoved",
                            {
                              before: summary.before,
                              beforeTag: (v) => <bdi>{v}</bdi>,
                            },
                          )}
                    </p>
                  )}
                  {change.after ? (
                    <MarkdownView
                      markdown={change.after}
                      entries={links}
                      variant="review"
                      headingLevel={3}
                    />
                  ) : change.kind === "remove" ? (
                    <p className={css.meta}>
                      {t("web.knowledgeReview.focusedReview.proposedRemoval", {
                        title: isolate(change.title),
                      })}
                    </p>
                  ) : null}
                  {!proposal.rationale && quoted(change.rationale)}
                </Fragment>
              );
            })}
            {rationale}
          </>
        )}
      </>,
      readOnlyDecline && formChange && (
        <ReviewChangeActions change={formChange} {...actions} />
      ),
    );
  }

  if (phone && phoneChange) {
    function openEnd() {
      leaveComments();
      focusNext.current = true;
      setPhoneEnd(true);
    }
    if (phoneEnd && !single) {
      return renderPane(
        <>
          {header}
          {!ownParty && (approveAll || pending.length === 0) && (
            <p role="status" className={css.outcome}>
              {batchReceipt}
            </p>
          )}
          <ul
            className={css.phoneSummary}
            aria-label={t("web.knowledgeReview.focusedReview.changesInBatch")}
          >
            {changes.map((change) => {
              const status = statusFor(change);
              return (
                <li key={change.id}>
                  <Button
                    variant="ghost"
                    size="touch"
                    onClick={() => {
                      revealChange(change.id);
                    }}
                  >
                    <span className={css.phoneSummaryWords}>
                      <strong>{change.title}</strong>
                      {status && <span>{status}</span>}
                    </span>
                  </Button>
                </li>
              );
            })}
          </ul>
        </>,
        viewer && pending.length > 0
          ? viewerFoot
          : !ownParty &&
              !hasPendingUnapprovable &&
              approveAll &&
              pending.length > 0 && (
                <div className={css.phoneStack}>
                  <ReadFirstButton
                    textKey={
                      firstUnread ? changeKeys[firstUnread.id] : undefined
                    }
                    needsRest={Boolean(firstUnread)}
                    variant="primary"
                    size="touch"
                    disabled={held || (!firstUnread && !batchReady)}
                    onShowRest={() => {
                      if (firstUnread) revealChange(firstUnread.id);
                    }}
                    onClick={submitBatch}
                  >
                    {approvalLabel}
                  </ReadFirstButton>
                  <Button
                    variant="secondary"
                    size="touch"
                    onClick={() => {
                      const target = firstUnread?.id ?? pending[0]?.id;
                      if (target) revealChange(target);
                    }}
                  >
                    {t("web.knowledgeReview.focusedReview.decideOneByOne")}
                  </Button>
                  {!batchReady && (
                    <p className={css.outcome}>
                      {t("web.knowledgeReview.focusedReview.viewEveryChange")}
                    </p>
                  )}
                </div>
              ),
        <Cover
          title={
            batchReady ? t("web.knowledgeReview.focusedReview.allSeen") : words
          }
          hue="rules"
          variant="entry"
          phoneBack={
            backAllowed
              ? {
                  label: t("web.knowledge.position", {
                    position: format.number(changes.length),
                    total: format.number(changes.length),
                  }),
                  onBack: leaveReview,
                }
              : undefined
          }
        />,
      );
    }
    const statusCode = statusCodeFor(phoneChange);
    const followingChange = changes[phoneIndex + 1];
    const reviewComplete = single && Boolean(decisions[phoneChange.id]);
    const title = single ? entryTitle : phoneChange.title;
    return renderPane(
      <>
        <header className={css.requestHead}>
          {!single && (
            <p className={css.meta} aria-live="polite">
              {statusCode
                ? t("web.knowledgeReview.focusedReview.positionWithStatus", {
                    position: format.number(phoneIndex + 1),
                    total: format.number(changes.length),
                    status: statusCode,
                  })
                : t("web.knowledge.position", {
                    position: format.number(phoneIndex + 1),
                    total: format.number(changes.length),
                  })}
            </p>
          )}
          <Heading {...headingProps}>
            {reviewComplete
              ? t("web.knowledgeReview.focusedReview.reviewComplete")
              : title}
          </Heading>
          {reviewComplete && <p>{title}</p>}
          {secondLine()}
          {notices}
          {outcome && <OutcomeLine outcome={outcome} />}
          {reviewComplete && commentsLauncher}
        </header>
        <ChangeEvidence
          context={context}
          key={phoneChange.id}
          proposal={proposal}
          change={phoneChange}
          kindLine={kindLineFor(phoneChange)}
          impact={impactFor(phoneChange)}
          pending={pendingIds.has(phoneChange.id)}
          textKey={changeKeys[phoneChange.id]}
          titleLevel={2}
          layout="inline"
          why={whyOf(phoneChange)}
          detailsOpen={opening.preview}
          decisions={decisions}
          drafts={ruleDrafts}
          links={links}
          onViewed={markViewed}
        />
        {!reviewComplete && commentsLauncher}
        {!single && form && !commentsSheet && (
          <ReviewChangeActions change={phoneChange} {...actions} />
        )}
      </>,
      single ? (
        changeFoot(phoneChange)
      ) : form ? (
        commentsSheet && (
          <ReviewChangeActions change={phoneChange} {...actions} />
        )
      ) : (
        <div className={css.phoneStack}>
          {changeFoot(phoneChange)}
          <Button
            variant="ghost"
            size="touch"
            onClick={() => {
              if (followingChange) revealChange(followingChange.id);
              else openEnd();
            }}
          >
            {followingChange
              ? t("web.knowledgeReview.focusedReview.next")
              : t("web.knowledgeReview.focusedReview.finishReview")}
          </Button>
        </div>
      ),
    );
  }

  if (current) {
    return renderPane(
      <>
        {header}
        {commentsPanel ? (
          rationale
        ) : (
          <article>
            <ChangeEvidence
              context={context}
              key={current.id}
              proposal={proposal}
              change={current}
              kindLine={kindLineFor(current)}
              impact={impactFor(current)}
              pending={pendingIds.has(current.id)}
              textKey={changeKeys[current.id]}
              titleLevel={2}
              layout={layout}
              why={whyOf(current)}
              detailsOpen={opening.preview}
              decisions={decisions}
              drafts={ruleDrafts}
              links={links}
              onViewed={markViewed}
            />
          </article>
        )}
        {pending.length > 0 && commentsLauncher}
        {commentsPanel}
      </>,
      changeFoot(current),
      coverHead,
    );
  }

  // Comments covers the open change, so its form moves into the foot beside the thread.
  const openChange = changes.find(({ id }) => id === open);
  const batchFoot =
    pending.length === 0 ? (
      <p className={css.outcome} role="status">
        {batchReceipt}
      </p>
    ) : viewer ? (
      viewerFoot
    ) : (
      approveAll && (
        <ChangeActions
          progressClassName={css.outcome}
          changes={reviewable}
          viewed={[...seen.keys()]}
          settled={settled}
          textKeys={changeKeys}
          openKey={changeKeys[open]}
          onShowRest={
            commentsPanel
              ? () => {
                  const target =
                    (open && !isTextRead(changeKeys[open]) && open) ||
                    firstUnread?.id;
                  leaveComments();
                  if (target) revealChange(target);
                }
              : () => {
                  const key = changeKeys[open];
                  if (key) showRest(key);
                }
          }
          nextChange={nextChange}
          onReviewReady={() => focusReady.current?.focus()}
          approveRemaining={held ? undefined : submitBatch}
          actionSize="lg"
          canApprove={!hasPendingRule}
          canReviewMore={hasPendingRule}
          approvalLabel={approvalLabel}
          actionRef={focusReady}
        />
      )
    );
  return renderPane(
    <>
      {header}
      {commentsPanel || (
        <Accordion
          value={open ? [open] : []}
          onValueChange={(value) => {
            setOpen(value.at(-1) ?? "");
            setForm(null);
          }}
        >
          {changes.map((change) => (
            <AccordionItem key={change.id} value={change.id}>
              <AccordionHeader>
                <AccordionTrigger
                  className={css.changeTrigger}
                  ref={(button) => {
                    if (button) itemTriggers.current.set(change.id, button);
                    else itemTriggers.current.delete(change.id);
                  }}
                >
                  <ChangeRowLabel change={change} status={statusFor(change)} />
                </AccordionTrigger>
              </AccordionHeader>
              <AccordionPanel className={css.changePanel}>
                {open === change.id && (
                  <div className={css.article}>
                    <ChangeEvidence
                      context={context}
                      proposal={proposal}
                      change={change}
                      kindLine={kindLineFor(change)}
                      impact={impactFor(change)}
                      pending={pendingIds.has(change.id)}
                      textKey={changeKeys[change.id]}
                      markRule
                      layout={phone ? "inline" : layout}
                      why={proposal.rationale ? undefined : change.rationale}
                      detailsOpen={opening.preview}
                      decisions={decisions}
                      drafts={ruleDrafts}
                      links={links}
                      onViewed={markViewed}
                    />
                    {changeFoot(change)}
                  </div>
                )}
              </AccordionPanel>
            </AccordionItem>
          ))}
        </Accordion>
      )}
    </>,
    form
      ? commentsPanel && openChange && (
          <ReviewChangeActions change={openChange} {...actions} />
        )
      : !ownParty && batchFoot && (
          <div className={css.batchFooter}>{batchFoot}</div>
        ),
    coverHead,
  );
}
