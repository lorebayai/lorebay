"use client";

import { useTranslations } from "#translator";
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
import { CapabilityLine } from "@lorebay/ui/capability-line";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { Link } from "@lorebay/ui/link";
import { MarkdownView } from "@lorebay/ui/markdown-view";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { RequestChip } from "@lorebay/ui/request-chip";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import { Tag } from "@lorebay/ui/tag";
import { ArrowLeft, Eye, MessageSquare } from "lucide-react";
import {
  Fragment,
  useCallback,
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import {
  allowedRouteHref,
  followRouteLink,
  isPlainLinkClick,
  viewStateKey,
} from "../../../../shell/route-navigation";
import { OverlayPresence } from "../../../../shell/overlay-presence";
import {
  CommentsPanel,
  commentLauncher,
  type RecordComments,
} from "../../comments/comments-panel";
import { ChangeActions } from "../../requests/waiting-on-you/knowledge-review";
import { knowledgeLinks } from "../library/model";
import css from "./focused-review.module.css";
import {
  ReviewChangeActions,
  UnapprovableRule,
  type FormDraft,
  type FormMode,
} from "./review-change-actions";
import { WithdrawnMeta, WithdrawnOutcome } from "./review-withdrawn";
import {
  ChangeEvidence,
  ResultPreview,
  type DiffLayout,
} from "./review-evidence";
import {
  changeRevision,
  changeStatus,
  isRuleChange,
  previewApprovals,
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

const changeKinds = {
  edit: undefined,
  new: "New entry",
  move: "Move",
  rename: "Rename",
  remove: "Removal",
  rule: "Becomes a Rule",
} as const;

function ChangeRowLabel({
  change,
  status,
}: {
  change: Change;
  status?: string;
}) {
  const detail = [status, changeKinds[change.kind]].filter(Boolean).join(" · ");
  return (
    <span className={css.changeTitle}>
      <span>{change.title}</span>
      {detail && <span className={css.kind}>{detail}</span>}
    </span>
  );
}

export function FocusedReview({
  proposal,
  decisions: allDecisions,
  opening,
  context,
  onViewedChange,
  phone,
  onDecision,
  onApproveAll,
  onEntry,
  onBack,
  backHref,
  focusOnOpen,
  arrangeConfirmation = false,
  ruleSnapshot,
  completedAction,
  paneRef,
  comments: recordComments,
  editOnApprove = true,
  approveAll = true,
  outcome,
}: {
  proposal: Proposal;
  decisions: Decisions;
  context: ReviewContext;
  opening: ReviewOpening;
  onViewedChange?: (viewed: readonly string[]) => void;
  phone: boolean;
  onDecision: (id: string, decision: Decision) => void;
  onApproveAll: (decisions: Decisions) => void;
  onEntry?: (id: string, intent?: ReviewEntryIntent) => void;
  onBack?: () => void;
  backHref?: string;
  focusOnOpen: boolean;
  arrangeConfirmation?: boolean;
  ruleSnapshot?: Omit<RuleConfirmationSnapshot, "proposal" | "agent">;
  completedAction?: ReactNode;
  paneRef?: Ref<HTMLElement>;
  comments?: RecordComments;
  editOnApprove?: boolean;
  approveAll?: boolean;
  outcome?: WriteOutcome;
}) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = context.webBase ?? inheritedBase;
  const { navigation } = context;
  const comments =
    !proposal.erasure && isReleased("comments", navigation.released)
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
  const [layout, setLayout] = useState<DiffLayout>("inline");
  const [showResult, setShowResult] = useState(!!opening.preview);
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
  const preview = context.preview(
    proposal,
    reversalBlocked
      ? decisions
      : previewApprovals(proposal, decisions, ruleDrafts),
  );
  const { markdown: links } = knowledgeLinks(
    preview,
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
  const activeHeading = useRef<HTMLHeadingElement>(null);
  const paneBody = useRef<HTMLDivElement>(null);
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
  const formRevision = formChange && revisions.get(formChange.id);
  const form =
    formState?.revision === formRevision ? (formState?.mode ?? null) : null;
  if (formState && !form) setForm(null);
  const actionSize = phone ? "touch" : "lg";
  const ownParty = proposal.condition === "own-party";
  const decidedElsewhere = proposal.condition === "decided";
  const viewer = proposal.condition === "viewer";
  const pending = decidedElsewhere
    ? []
    : changes.filter(
        ({ id, stale, withdrawn }) => !stale && !withdrawn && !decisions[id],
      );
  const stale = changes.filter((change) => change.stale);
  const withdrawnChanges = changes.filter((change) => change.withdrawn);
  const reviewable = changes.filter(
    (change) => !change.stale && !change.withdrawn,
  );
  const declined = changes.filter(
    ({ id }) => decisions[id]?.kind === "declined",
  ).length;
  const approved = changes.filter(
    ({ id }) => decisions[id]?.kind === "approved",
  ).length;
  const isViewed = (id: string) => seen.has(id) || Boolean(decisions[id]);
  const viewedCount = reviewable.filter(({ id }) => isViewed(id)).length;
  const hasPendingRule = pending.some(({ id }) => ruleIds.has(id));
  const hasPendingUnapprovable = pending.some((change) => change.unapprovable);
  const approvable = changes.some((change) => !change.unapprovable);
  const batchReady =
    !ownParty &&
    !viewer &&
    !reversalBlocked &&
    pending.length > 0 &&
    viewedCount === reviewable.length &&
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
      context,
      confirmationRule,
      reviewAfter(confirmationRule, confirmationDraft, context),
    );
  const settled = Object.fromEntries(
    reviewable.flatMap(({ id }) => {
      const decision = decisions[id];
      return decision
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
  const receipt = [
    approved ? `${String(approved)} approved` : "",
    declined ? `${String(declined)} declined` : "",
    withdrawnChanges.length
      ? `${String(withdrawnChanges.length)} withdrawn`
      : "",
    stale.length ? `${String(stale.length)} needs redoing` : "",
  ]
    .filter(Boolean)
    .join(" · ");
  const hasRecordedReviewer = reviewable.some(
    ({ id }) => decisions[id]?.recordedBy,
  );
  const batchReceipt = pending.length ? (
    `${String(viewedCount)} of ${String(reviewable.length)} viewed`
  ) : (approved || declined) && !hasRecordedReviewer ? (
    <>
      <span>{receipt} by</span>
      <ActorMark actor={reviewer} />
    </>
  ) : (
    receipt
  );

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
      decisionAllowed: !viewer && !decidedElsewhere,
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
    if (lastFocus.current === null) return;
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
  }, [decisions]);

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
    setShowResult(false);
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
      return (
        active?.decisionAllowed &&
        active.revisions.get(change.id) === revision &&
        active.pending.some(({ id }) => id === change.id) &&
        (decision.kind === "declined" || active.approvalAllowed)
      );
    };
    if (!currentAllows()) return;
    markViewed(change.id, revision);
    if (!currentAllows()) return;
    setForm(null);
    const following =
      !phone && !single && pending.find(({ id }) => id !== change.id);
    if (commentsSheet) settleFocus.current = "sheet";
    else if (following && !commentsOpen) revealChange(following.id);
    else lastFocus.current = change.id;
    onDecision(change.id, { ...decision, revision: changeRevision(change) });
  }

  function nextChange() {
    const next =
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

  function evidenceChange(change: Change): Change {
    if (!ruleIds.has(change.id)) return change;
    const after = reviewAfter(
      change,
      decisions[change.id] ?? ruleDrafts[change.id],
      context,
    );
    const limit = ruleImpact(context, change, after);
    const effects = change.effects.filter(
      (effect) => !effect.startsWith("Rules limit"),
    );
    return {
      ...change,
      effects: limit ? [...effects, limit.text] : change.effects,
    };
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
          reviewChangeKey(proposal.id, change),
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
    decisions,
    phone,
    single,
    ownParty,
    decidedElsewhere,
    form,
    draft: formDraft,
    reviewer,
    agent: proposal.agent,
    revised: proposal.condition === "revised",
    folders: context.folders,
    ruleDrafts,
    ruleIds,
    editOnApprove,
    editTrigger,
    declineTrigger,
    isViewed,
    onOpenForm: openForm,
    onDraftChange: setFormDraft,
    onCancelForm: () => {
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
      ? `Approve all ${String(changes.length)}`
      : pending.length > 1
        ? `Approve the other ${String(pending.length)}`
        : "Approve 1";

  const Heading = phone ? DialogTitle : "h2";
  const headingProps = {
    ref: activeHeading,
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

  function renderPane(body: ReactNode, foot?: ReactNode) {
    const completed =
      !proposal.erasure &&
      pending.length === 0 &&
      stale.length === 0 &&
      completedAction;
    const pinned = (foot || completed) && (
      <>
        {foot}
        {completed}
      </>
    );
    const pane = (
      <section
        className={css.review}
        ref={paneRef}
        data-phone={phone || undefined}
        aria-labelledby={phone ? undefined : headingId}
      >
        <div
          className={css.paneBody}
          ref={paneBody}
          tabIndex={phone ? 0 : undefined}
          role={phone ? "region" : undefined}
          aria-label={phone ? "Proposal details" : undefined}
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
          <div className={css.phoneHead}>
            {backAllowed && (
              <Button
                className={css.phoneBack}
                size="touch"
                variant="ghost"
                leadingIcon={ArrowLeft}
                render={back ? <a href={back} /> : undefined}
                onClick={(event) => {
                  if (back) followRouteLink(event, back, navigation.onNavigate);
                  else onBack?.();
                }}
              >
                Back to Review
              </Button>
            )}
          </div>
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
    : (reversalEntry?.name ?? proposal.title);
  const requestMeta = (
    <div className={css.requestMeta}>
      {rule ? <Tag icon={Eye}>Rule change</Tag> : <RequestChip kind="Review" />}
      <span>{proposal.age}</span>
    </div>
  );
  const reference = (
    <div className={css.reference}>
      {spaceHref ? (
        <Link
          href={spaceHref}
          onClick={(event) => {
            followRouteLink(event, spaceHref, navigation.onNavigate);
          }}
        >
          {crew.name}
        </Link>
      ) : (
        crew.name
      )}
      {entryTitle && (
        <>
          <span aria-hidden="true">·</span>
          {entryId && entryHref ? (
            <Link
              href={entryHref}
              onClick={(event) => {
                if (onEntry && isPlainLinkClick(event)) {
                  event.preventDefault();
                  onEntry(entryId);
                } else followRouteLink(event, entryHref, navigation.onNavigate);
              }}
            >
              {entryTitle}
            </Link>
          ) : (
            <span>{entryTitle}</span>
          )}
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
            "Lorebay by rule"
          ) : (
            <AgentMark name={proposal.agent} harness={proposal.harness} />
          )}{" "}
          <span>for {proposal.sponsor}</span>
        </>
      )}
    </span>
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
      Viewers can read this proposal.
    </CapabilityLine>
  );
  function changeFoot(change: Change) {
    return viewer &&
      !decisions[change.id] &&
      !change.stale &&
      !change.withdrawn ? (
      viewerFoot
    ) : (
      <ReviewChangeActions change={change} {...actions} />
    );
  }

  if (proposal.erasure) {
    const { erasure } = proposal;
    const recorded = changes.flatMap(({ id }) => {
      const decision = decisions[id];
      return decision ? [{ id, decision }] : [];
    });
    return renderPane(
      <header className={css.requestHead}>
        {reference}
        {byline}
        <Heading {...headingProps}>
          Change erased by {erasure.name} ·{" "}
          <time dateTime={erasure.isoDate}>{erasure.date}</time>
        </Heading>
        <p className={css.outcome}>
          The proposal’s text, rationale and difference were erased.
        </p>
      </header>,
      recorded.length > 0 && (
        <div className={css.outcomes}>
          {recorded.map(({ id, decision }) => (
            <p key={id} className={css.outcome} role="status">
              <span>{changeStatus(decision, true)} by</span>
              <ActorMark actor={decision.recordedBy?.reviewer ?? reviewer} />
              {decision.reason && <span>· {decision.reason}</span>}
            </p>
          ))}
        </div>
      ),
    );
  }

  if (reversing && first && !decisions[first.id] && !confirmationRule) {
    const entry = reversalEntry;
    const clean = !reversalBlocked;
    return renderPane(
      <>
        <header className={css.requestHead}>
          {requestMeta}
          {reference}
          {byline}
          <Heading {...headingProps}>{proposal.title}</Heading>
          {!clean && (
            <p className={css.outcome}>
              This reversal does not apply cleanly to the current text.
            </p>
          )}
        </header>
        <ChangeEvidence
          proposal={proposal}
          change={first}
          context={context}
          layout={layout}
          result={false}
          decisions={decisions}
          drafts={ruleDrafts}
          links={links}
          onViewed={markViewed}
          titleLevel={2}
        />
        {!clean && entry && (
          <section className={css.evidence} aria-label="Current text">
            <h3>Current text</h3>
            <MarkdownView markdown={entry.body} entries={links} />
          </section>
        )}
      </>,
      <div className={css.actions}>
        {first.unapprovable && <UnapprovableRule />}
        {clean && !first.unapprovable && (
          <Button
            size={actionSize}
            variant="primary"
            onClick={() => {
              if (rule) openStepUp(first);
              else finish(first, { kind: "approved" });
            }}
          >
            {rule ? "Continue to approval" : "Approve"}
          </Button>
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
            Edit entry
          </Button>
        )}
        <Button
          size={actionSize}
          onClick={() => {
            finish(first, { kind: "declined" });
          }}
        >
          Dismiss proposal
        </Button>
      </div>,
    );
  }

  if (confirmationRule) {
    const stepUp = confirmationRule.stepUp;
    const operation = ruleOperation(confirmationRule, context);
    const handoff =
      stepUp &&
      isReleased("step_up", navigation.released) &&
      allowedRouteHref(base, navigation, stepUp.href, [
        "request_link",
        "goal_link",
        "step_up_link",
      ]);
    const confirm = (!stepUp || handoff) && (
      <Button
        size={actionSize}
        variant="primary"
        disabled={!impact || Boolean(impact.restriction)}
        data-agent-confirm={`${operation} this Rule`}
        render={handoff ? <a href={handoff} /> : undefined}
        onClick={(event) => {
          if (!impact || impact.restriction) return;
          if (handoff) {
            followRouteLink(event, handoff, navigation.onNavigate);
            return;
          }
          closeStepUp();
          finish(confirmationRule, { kind: "approved", ...confirmationDraft });
        }}
      >
        Approve Rule
      </Button>
    );
    const cancel = (
      <Button
        size={actionSize}
        variant={arrangeConfirmation ? "secondary" : "ghost"}
        onClick={closeStepUp}
      >
        Back to Rule change
      </Button>
    );
    return renderPane(
      <>
        <header className={css.requestHead}>
          {requestMeta}
          {reference}
          {byline}
          <Heading {...headingProps}>Approve Rule change</Heading>
        </header>
        <RuleConfirmation
          rule={confirmationRule}
          after={reviewAfter(confirmationRule, confirmationDraft, context)}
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
      </>,
      <div
        className={css.actions}
        data-confirmation={arrangeConfirmation || undefined}
      >
        {arrangeConfirmation && !phone ? (
          <>
            {cancel}
            {confirm}
          </>
        ) : (
          <>
            {confirm}
            {cancel}
          </>
        )}
      </div>,
    );
  }

  const countWord =
    ["", "one", "two", "three"][pending.length] ?? pending.length;
  const words =
    pending.length === 0
      ? stale.length
        ? "Needs redoing"
        : "Review complete"
      : rule
        ? `Review the Rule change to ${proposal.title}.`
        : `Review ${String(countWord)} ${pending.length === 1 ? "change" : "changes"} to ${proposal.title}.`;
  const notices = (
    <>
      {proposal.condition === "revised" && (
        <p className={css.outcome} role="status">
          Changed since you opened it. Read the updated words before{" "}
          {approvable ? "approving" : "deciding"}.
        </p>
      )}
      {ownParty && approvable && (
        <p className={css.outcome}>
          Your agent proposed this, so an owner or admin approves it.
        </p>
      )}
    </>
  );
  const rationale = proposal.rationale ? (
    <p className={css.rationale}>
      <q>{proposal.rationale}</q>
    </p>
  ) : null;
  const header = (
    <header className={css.requestHead}>
      {requestMeta}
      {reference}
      {byline}
      <Heading {...headingProps}>{words}</Heading>
      {notices}
      {outcome && <OutcomeLine outcome={outcome} />}
      {rationale}
      {commentsLauncher}
    </header>
  );
  const tools = (
    <div className={css.tools}>
      <SegmentedControl
        className={css.wideToggle}
        aria-label="Difference layout"
        value={layout}
        onValueChange={(value) => {
          if (value === "inline" || value === "side-by-side") {
            setShowResult(false);
            setLayout(value);
          }
        }}
      >
        <SegmentedControlItem className={css.toolOption} value="inline">
          Inline
        </SegmentedControlItem>
        <SegmentedControlItem className={css.toolOption} value="side-by-side">
          Side by side
        </SegmentedControlItem>
      </SegmentedControl>
      <Button
        size="lg"
        variant="ghost"
        onClick={() => {
          setForm(null);
          setShowResult((value) => !value);
        }}
      >
        {showResult ? "Back to changes" : "Preview as approved"}
      </Button>
    </div>
  );

  if (decidedElsewhere) {
    const settlement = proposal.settlement;
    const withdrawal = proposal.withdrawal;
    const outcome = settlement ? (
      <>
        <Avatar size="sm" aria-hidden="true">
          <AvatarFallback>{settlement.initials}</AvatarFallback>
        </Avatar>
        <span>{settlement.name} approved this</span>
      </>
    ) : (
      "Already decided"
    );
    return renderPane(
      <>
        <header className={css.requestHead}>
          {requestMeta}
          {reference}
          {byline}
          <Heading {...headingProps} className={css.decisionTitle}>
            {withdrawal
              ? "Withdrawn"
              : phone && single
                ? "Review complete"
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
              return (
                <Fragment key={change.id}>
                  {summary && (
                    <p className={css.meta}>
                      {summary.after
                        ? summary.before
                          ? `Summary · ${summary.before} → ${summary.after}`
                          : `Summary · ${summary.after}`
                        : `Summary · Removed (${summary.before})`}
                    </p>
                  )}
                  {change.after ? (
                    <MarkdownView
                      markdown={change.after}
                      entries={links}
                      variant="compact"
                      headingLevel={3}
                    />
                  ) : change.kind === "remove" ? (
                    <p className={css.meta}>
                      Proposed removal of {change.title}.
                    </p>
                  ) : null}
                </Fragment>
              );
            })}
            {rationale}
          </>
        )}
      </>,
    );
  }

  if (phone && phoneChange) {
    function openEnd() {
      leaveComments();
      focusNext.current = true;
      setShowResult(false);
      setPhoneEnd(true);
    }
    if (phoneEnd && !single) {
      return renderPane(
        <>
          {header}
          {!ownParty && (
            <p role="status" className={css.outcome}>
              {batchReceipt}
            </p>
          )}
          <ul className={css.phoneSummary} aria-label="Changes in this batch">
            {changes.map((change) => {
              const status = changeStatus(
                decisions[change.id],
                ownParty ? undefined : isViewed(change.id),
                change.stale,
                Boolean(change.withdrawn),
              );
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
                  <Button
                    variant="primary"
                    size="touch"
                    disabled={!batchReady}
                    onClick={submitBatch}
                  >
                    {approvalLabel}
                  </Button>
                  {!batchReady && (
                    <p className={css.outcome}>
                      View every change you can approve to approve them
                      together.
                    </p>
                  )}
                </div>
              ),
      );
    }
    const status = changeStatus(
      decisions[phoneChange.id],
      ownParty ? undefined : isViewed(phoneChange.id),
      phoneChange.stale,
      Boolean(phoneChange.withdrawn),
    );
    const kind = changeKinds[phoneChange.kind];
    const followingChange = changes[phoneIndex + 1];
    const reviewComplete =
      single && Boolean(decisions[phoneChange.id]) && !phoneChange.stale;
    return renderPane(
      <>
        <header className={css.requestHead}>
          <p className={css.meta} aria-live="polite">
            Change {phoneIndex + 1} of {changes.length}
            {status && ` · ${status.toLowerCase()}`}
          </p>
          <div className={css.changeHeading}>
            <Heading {...headingProps}>
              {reviewComplete ? "Review complete" : phoneChange.title}
            </Heading>
            {kind && <span className={css.kind}>{kind}</span>}
          </div>
          {reviewComplete && <p>{phoneChange.title}</p>}
          {reference}
          <div className={css.phoneAttribution}>
            {byline}
            <span>{proposal.age}</span>
          </div>
          {notices}
          {outcome && <OutcomeLine outcome={outcome} />}
          {rationale}
          {commentsLauncher}
        </header>
        <SegmentedControl
          className={css.phoneToggle}
          aria-label="Change preview"
          value={showResult ? "result" : "changes"}
          onValueChange={(value) => {
            if (!value) return;
            setForm(null);
            setShowResult(value === "result");
          }}
        >
          <SegmentedControlItem className={css.phoneToggleItem} value="changes">
            Changes
          </SegmentedControlItem>
          <SegmentedControlItem className={css.phoneToggleItem} value="result">
            Result
          </SegmentedControlItem>
        </SegmentedControl>
        <ChangeEvidence
          context={context}
          key={phoneChange.id}
          proposal={proposal}
          change={evidenceChange(phoneChange)}
          titleLevel={2}
          layout="inline"
          result={showResult}
          decisions={decisions}
          drafts={ruleDrafts}
          links={links}
          onViewed={markViewed}
        />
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
            {followingChange ? "Next change" : "Finish review"}
          </Button>
        </div>
      ),
    );
  }

  if (current) {
    const kind = changeKinds[current.kind];
    return renderPane(
      <>
        {header}
        {commentsPanel || (
          <>
            {tools}
            <article className={css.article}>
              {!showResult && (
                <div className={css.changeHeading}>
                  <h3>{current.title}</h3>
                  {kind && <span className={css.kind}>{kind}</span>}
                </div>
              )}
              <ChangeEvidence
                context={context}
                key={current.id}
                proposal={proposal}
                change={evidenceChange(current)}
                layout={layout}
                result={showResult}
                decisions={decisions}
                drafts={ruleDrafts}
                links={links}
                onViewed={markViewed}
              />
            </article>
          </>
        )}
      </>,
      changeFoot(current),
    );
  }

  // Comments covers the open change, so its form moves into the foot beside the thread.
  const openChange = changes.find(({ id }) => id === open);
  return renderPane(
    <>
      {header}
      {commentsPanel || tools}
      {commentsPanel ? null : showResult ? (
        <ResultPreview
          context={context}
          proposal={proposal}
          decisions={decisions}
          drafts={ruleDrafts}
        />
      ) : (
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
                  <ChangeRowLabel
                    change={change}
                    status={changeStatus(
                      decisions[change.id],
                      ownParty ? undefined : isViewed(change.id),
                      change.stale,
                      Boolean(change.withdrawn),
                    )}
                  />
                </AccordionTrigger>
              </AccordionHeader>
              <AccordionPanel>
                {open === change.id && (
                  <div className={css.article}>
                    <ChangeEvidence
                      context={context}
                      proposal={proposal}
                      change={evidenceChange(change)}
                      layout={phone ? "inline" : layout}
                      result={false}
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
      : !ownParty && (
          <div className={css.footer}>
            {pending.length > 0 && viewer ? (
              viewerFoot
            ) : pending.length > 0 ? (
              <ChangeActions
                className={css.actions}
                progressClassName={css.outcome}
                changes={reviewable}
                viewed={[...seen.keys()]}
                settled={settled}
                nextChange={nextChange}
                onReviewReady={() => focusReady.current?.focus()}
                approveRemaining={approveAll ? submitBatch : undefined}
                actionSize="lg"
                canApprove={approveAll && !hasPendingRule}
                canReviewMore={approveAll && hasPendingRule}
                approvalLabel={approvalLabel}
                actionRef={focusReady}
              />
            ) : (
              <p className={css.outcome} role="status">
                {batchReceipt}
              </p>
            )}
          </div>
        ),
  );
}
