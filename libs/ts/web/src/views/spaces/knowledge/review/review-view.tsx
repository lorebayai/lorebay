"use client";

import type { ProposalNotMeControl } from "../../../../api/proposal-decision";

import { useTranslations } from "#translator";
import { isReleased } from "../../../../capabilities";
import { FrameWebBase } from "../../../../shell/app-frame";
import { PageListState } from "../../../../shell/state-view";
import { AddressStateView } from "../../../../shell/not-found/address-state-view";
import {
  allowedRouteHref,
  sceneScopeKey,
  viewStateKey,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import type { GoalDecisionResult } from "../../goals/confirm-achieved/confirm-achieved-view";
import { knowledgeAddress } from "../health/health-model";
import { Button } from "@lorebay/ui/button";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { Avatar, AvatarFallback } from "@lorebay/ui/avatar";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Icon } from "@lorebay/ui/icon";
import { Spine } from "@lorebay/ui/spine";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import { ArrowLeft, FileText } from "lucide-react";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
  type Ref,
} from "react";
import type { RecordComments } from "../../comments/comments-panel";
import { FocusedReview } from "./focused-review";
import type { TakeBackChange } from "./review-change-actions";
import {
  proposalDecisions,
  proposalRevision,
  reviewChangeKey,
  type Decisions,
  type ReviewChange,
  type ReviewContext,
  type ReviewEntryIntent,
  type ReviewOpening,
  type ReviewProposal,
} from "./review-model";
import { refusalText, thrownWrite } from "../../../../shell/action-result";
import css from "./review-view.module.css";

interface Selection {
  proposal: string;
  change?: string;
}

export interface ReviewSelection {
  proposalId: string;
  changeId: string;
}

export interface ReviewViewProps extends SceneNavigation {
  proposals: readonly ReviewProposal[];
  decisions: Decisions;
  otherWaits: readonly number[];
  phone: boolean;
  initial?: string;
  initialChangeId?: string;
  opening: ReviewOpening;
  hiddenRules: number;
  context: (proposal: ReviewProposal) => ReviewContext;
  onEntry: (id: string, intent?: ReviewEntryIntent) => void;
  onBack: () => void;
  onSettle: (
    proposal: ReviewProposal,
    decisions: Decisions,
    subject: { namespace: string; spaceId: string; proposalId: string },
  ) => GoalDecisionResult | Promise<GoalDecisionResult>;
  decisionStatus?: (
    proposal: ReviewProposal,
    change?: string,
  ) => WriteOutcome | undefined;
  decisionLocked?: (proposal: ReviewProposal, change?: string) => boolean;
  onTakeBack?: TakeBackChange;
  onNotMe?: ProposalNotMeControl;
  completedAction?: ReactNode;
  proposalActions?: (proposal: ReviewProposal) => ReactNode;
  renderChangeAction?: (change: ReviewChange) => ReactNode;
  /** Rendered while `proposal` is the one on screen. */
  signal?: (proposal: ReviewProposal) => ReactNode;
  paneRef?: Ref<HTMLElement>;
  commentsFor?: (
    proposal: ReviewProposal,
    change: ReviewChange,
  ) => RecordComments | undefined;
  onActiveChange?: (selection: ReviewSelection | undefined) => void;
  onCommentsOpenChange?: (open: boolean) => void;
  onDismissCommentLink?: () => void;
  editOnApprove?: boolean;
  onEditFirst?: (changeId: string) => void;
  approveAll?: boolean;
  writesClosed?: boolean;
}

export function ReviewView(props: ReviewViewProps) {
  const t = useTranslations();
  const frameBase = useContext(FrameWebBase);
  const claimed = useRef(new Set<string>());
  const [results, setResults] = useState<
    ReadonlyMap<string, NonNullable<GoalDecisionResult>>
  >(new Map());
  const capture = {
    results,
    submit(
      keys: readonly string[],
      target: string,
      send: () => GoalDecisionResult | Promise<GoalDecisionResult>,
    ) {
      if (!keys.length || keys.some((key) => claimed.current.has(key))) return;
      for (const key of keys) claimed.current.add(key);
      setResults((current) =>
        new Map(current).set(target, { kind: "pending" }),
      );
      async function run() {
        try {
          const answer = await send();
          if (!answer) {
            setResults((current) => {
              const next = new Map(current);
              next.delete(target);
              return next;
            });
            return;
          }
          if (answer.kind === "refused" || answer.kind === "unknown")
            for (const key of keys) claimed.current.delete(key);
          setResults((current) => new Map(current).set(target, answer));
        } catch (error) {
          const raw = thrownWrite(error);
          const answer =
            raw.kind === "refused"
              ? {
                  kind: "refused" as const,
                  message: refusalText(t, raw) ?? raw.message,
                }
              : "messageKey" in raw
                ? {
                    kind: "unknown" as const,
                    message: refusalText(t, raw) ?? raw.message,
                  }
                : raw;
          for (const key of keys) claimed.current.delete(key);
          setResults((current) => new Map(current).set(target, answer));
        }
      }
      void run();
    },
  };
  const scope = { ...props, webBase: props.webBase ?? frameBase };
  const baseHref = knowledgeAddress(scope);
  if (!baseHref)
    return (
      <AddressStateView
        state="unknown"
        phone={props.phone}
        onBack={props.onBack}
      />
    );
  return (
    <KnowledgeReview
      key={sceneScopeKey(scope)}
      {...scope}
      baseHref={baseHref}
      capture={capture}
    />
  );
}

function KnowledgeReview({
  namespace,
  spaceId,
  webBase,
  baseHref,
  navigation,
  capture,
  proposals,
  decisions,
  otherWaits,
  phone,
  initial,
  initialChangeId,
  opening,
  hiddenRules,
  context,
  onEntry,
  onBack,
  onSettle,
  decisionStatus,
  decisionLocked,
  onTakeBack,
  onNotMe,
  completedAction,
  proposalActions,
  renderChangeAction,
  signal,
  paneRef,
  commentsFor,
  onActiveChange,
  onCommentsOpenChange,
  onDismissCommentLink,
  editOnApprove = true,
  onEditFirst,
  approveAll = true,
  writesClosed = false,
}: ReviewViewProps & {
  webBase: string;
  baseHref: string;
  capture: {
    results: ReadonlyMap<string, NonNullable<GoalDecisionResult>>;
    submit: (
      keys: readonly string[],
      target: string,
      send: () => GoalDecisionResult | Promise<GoalDecisionResult>,
    ) => void;
  };
}) {
  const canWrite = navigation.permissions?.has("write_content") === true;
  function settle(proposal: ReviewProposal, results: Decisions) {
    if (!canWrite) return;
    const changes = proposal.changes.filter((change) => !!results[change.id]);
    if (changes.some(({ id }) => decisionLocked?.(proposal, id))) return;
    const keys = changes.map((change) =>
      viewStateKey(namespace, spaceId, reviewChangeKey(proposal.id, change)),
    );
    capture.submit(keys, viewStateKey(namespace, spaceId, proposal.id), () =>
      onSettle(proposal, results, {
        namespace,
        spaceId,
        proposalId: proposal.id,
      }),
    );
  }
  function reviewContext(proposal: ReviewProposal) {
    const supplied = context(proposal);
    return {
      ...supplied,
      baseHref,
      webBase,
      navigation,
      space: {
        ...supplied.space,
        href:
          allowedRouteHref(webBase, navigation, supplied.space.href, "space", {
            spaceId,
          }) ?? "",
      },
      entryHref: (id: string) =>
        allowedRouteHref(
          webBase,
          navigation,
          supplied.entryHref?.(id),
          "knowledge",
          { spaceId },
        ),
    };
  }
  function comments(proposal: ReviewProposal, change: ReviewChange) {
    const record = isReleased("comments", navigation.released)
      ? commentsFor?.(proposal, change)
      : undefined;
    if (!record) return;
    return canWrite
      ? record
      : {
          ...record,
          onSend: undefined,
          onEdit: undefined,
          onDelete: undefined,
        };
  }
  const [selected, setSelected] = useState<Selection | undefined | null>(
    initial === undefined
      ? undefined
      : { proposal: initial, change: initialChangeId },
  );
  const [declineDraft, setDeclineDraft] = useState<{
    proposal: ReviewProposal;
    wasReadOnly: boolean;
  }>();
  if (writesClosed && declineDraft && !declineDraft.wasReadOnly)
    setDeclineDraft({ ...declineDraft, wasReadOnly: true });
  const [openingRevision] = useState(() => {
    const proposal = proposals.find(({ id }) => id === initial);
    return proposal && proposalRevision(proposal);
  });
  const [seen, setSeen] = useState<ReadonlySet<string>>(() => {
    const proposal = proposals.find(({ id }) => id === initial);
    return new Set(
      proposal?.changes
        .filter(({ id }) => opening.viewed.includes(id))
        .map((change) => reviewChangeKey(proposal.id, change)),
    );
  });
  const [awaiting, setAwaiting] = useState<{
    decided: { proposal: string; change: string };
    next: Selection;
  }>();
  const [advanced, setAdvanced] = useState(0);
  const [batchSlot, setBatchSlot] = useState<HTMLElement | null>(null);
  const page = useRef<HTMLElement>(null);
  const restoreRow = useRef<string>(undefined);
  const [focusPane, setFocusPane] = useState(false);
  const [refusal, setRefusal] = useState<GoalDecisionResult>();
  const pageHeading = useRef<HTMLHeadingElement>(null);
  useLayoutEffect(() => {
    // The refresh after a refusal can remove the row, taking its button and dialog with it.
    if (refusal && document.activeElement === document.body)
      pageHeading.current?.focus();
  }, [refusal, proposals]);
  // Focus leaves the decision buttons, so a second Enter cannot decide the next change.
  useLayoutEffect(() => {
    if (advanced)
      page.current
        ?.querySelector<HTMLElement>("[data-review-heading]")
        ?.focus();
  }, [advanced]);
  if (awaiting) {
    const decided = proposals.find(
      ({ id }) => id === awaiting.decided.proposal,
    );
    if (
      decided &&
      proposalDecisions(decided, decisions)[awaiting.decided.change]
    ) {
      setAwaiting(undefined);
      setSelected(awaiting.next);
      setFocusPane(true);
      setAdvanced(advanced + 1);
    }
  }
  const t = useTranslations();
  const toReviewId = useId();
  const fromYouId = useId();
  const queue = proposals
    .map((proposal) => {
      const standing = proposalDecisions(proposal, decisions);
      const left = proposal.changes.filter(
        (change) =>
          (!change.stale ||
            (change.staleReason !== "removed" &&
              (proposal.mine || !change.noDeclineDecision))) &&
          !change.withdrawn &&
          !standing[change.id],
      );
      return { proposal, left };
    })
    .filter(
      ({ proposal, left }) =>
        left.length &&
        !proposal.erasure &&
        proposal.condition !== "decided" &&
        proposal.condition !== "viewer",
    );
  const rows = queue.flatMap(({ proposal, left }) =>
    left.map((change) => ({
      proposal,
      change,
      key: reviewChangeKey(proposal.id, change),
    })),
  );
  const you = rows.filter(({ proposal }) => proposal.group === "you");
  const own = rows.filter(({ proposal }) => proposal.group === "agents");
  const also = rows.filter(({ proposal }) => proposal.group === "also");
  const first = you[0] ?? own[0] ?? also[0];
  const active =
    selected !== undefined
      ? selected
      : !phone && first
        ? { proposal: first.proposal.id, change: first.change.id }
        : undefined;
  const liveProposal = proposals.find(({ id }) => id === active?.proposal);
  const keptProposal =
    declineDraft?.wasReadOnly &&
    (selected === undefined || selected?.proposal === declineDraft.proposal.id)
      ? declineDraft.proposal
      : undefined;
  const current = liveProposal ?? keptProposal;
  const activeChange = current
    ? (current.changes.find(({ id }) => id === active?.change)?.id ??
      queue.find(({ proposal }) => proposal.id === current.id)?.left[0]?.id ??
      current.changes[0]?.id)
    : undefined;
  const activeProposalId = liveProposal?.id;
  const activeChangeObj = liveProposal?.changes.find(
    ({ id }) => id === activeChange,
  );
  const reportActiveChange = useEffectEvent(
    (selection: ReviewSelection | undefined) => {
      onActiveChange?.(selection);
    },
  );
  useEffect(() => {
    reportActiveChange(
      activeProposalId && activeChange
        ? { proposalId: activeProposalId, changeId: activeChange }
        : undefined,
    );
  }, [activeProposalId, activeChange]);
  const activeKey = rows.find(
    ({ proposal, change }) =>
      proposal.id === current?.id && change.id === activeChange,
  )?.key;
  const paneReadOnly = writesClosed || !liveProposal;
  const outcome =
    current &&
    (decisionStatus?.(current, activeChange) ??
      capture.results.get(viewStateKey(namespace, spaceId, current.id)));
  const currentComments =
    liveProposal &&
    !liveProposal.erasure &&
    activeChangeObj &&
    !activeChangeObj.erasure
      ? comments(liveProposal, activeChangeObj)
      : undefined;
  const revision = current && proposalRevision(current);
  const empty = !queue.length && !current;
  const erasedOnly = Boolean(current?.erasedAt && !current.changes.length);

  function rowButtons() {
    return Array.from(
      page.current?.querySelectorAll<HTMLButtonElement>(
        "button[data-queue-row]",
      ) ?? [],
    );
  }

  async function takeBack(proposal: ReviewProposal, changeId: string) {
    setRefusal(undefined);
    const outcome = await onTakeBack?.(proposal, changeId);
    if (outcome?.kind !== "refused") return outcome;
    setRefusal(outcome);
    return undefined;
  }

  function leaveChange() {
    setRefusal(undefined);
    setAwaiting(undefined);
  }

  function choose(row: (typeof rows)[number], keyboard: boolean) {
    const samePane = row.proposal.id === current?.id;
    if (!samePane) setDeclineDraft(undefined);
    leaveChange();
    restoreRow.current = row.key;
    setFocusPane(keyboard);
    setSelected({ proposal: row.proposal.id, change: row.change.id });
    if (keyboard && samePane)
      requestAnimationFrame(() =>
        page.current
          ?.querySelector<HTMLElement>("[data-review-heading]")
          ?.focus(),
      );
  }

  function advanceAfter(proposalId: string, changeIds: readonly string[]) {
    const decided = (row: (typeof rows)[number]) =>
      row.proposal.id === proposalId && changeIds.includes(row.change.id);
    // Rows behind the closed line stay out of the way unless one is open.
    const order = also.some(decided)
      ? [...you, ...own, ...also]
      : [...you, ...own];
    const at = order.findIndex(decided);
    const next =
      order.slice(at + 1).find((row) => !decided(row)) ??
      order.find((row) => !decided(row));
    const last = changeIds.at(-1);
    setAwaiting(
      next && last
        ? {
            decided: { proposal: proposalId, change: last },
            next: { proposal: next.proposal.id, change: next.change.id },
          }
        : undefined,
    );
  }

  function handleQueueKeys(event: KeyboardEvent<HTMLUListElement>) {
    const buttons = rowButtons();
    const index = buttons.findIndex((row) => row === event.target);
    if (index < 0) return;
    let next: HTMLButtonElement | undefined;
    switch (event.key) {
      case "ArrowDown":
        next = buttons[index + 1];
        break;
      case "ArrowUp":
        next = buttons[index - 1];
        break;
      case "Home":
        next = buttons[0];
        break;
      case "End":
        next = buttons.at(-1);
        break;
      case "ArrowRight": {
        const row = rows.find(
          ({ key }) => key === buttons[index]?.dataset.queueRow,
        );
        if (row) choose(row, true);
        break;
      }
      default:
        return;
    }
    event.preventDefault();
    next?.focus();
  }

  function backFromReview() {
    setDeclineDraft(undefined);
    leaveChange();
    setSelected(null);
    requestAnimationFrame(() => {
      const row = rowButtons().find(
        (item) => item.dataset.queueRow === (restoreRow.current ?? activeKey),
      );
      (
        row ??
        rowButtons()[0] ??
        page.current?.querySelector<HTMLButtonElement>("button")
      )?.focus();
    });
  }

  const section = (items: typeof rows) => (
    <>
      <ul className={css.rows} onKeyDown={handleQueueKeys}>
        {items.map((row) => (
          <li key={row.key}>
            <button
              type="button"
              className={css.row}
              data-queue-row={row.key}
              aria-current={row.key === activeKey ? "true" : undefined}
              onClick={(event) => {
                choose(row, event.detail === 0);
              }}
            >
              <Icon
                icon={FileText}
                className={row.change.kind === "new" ? css.newPage : undefined}
              />
              <span className={css.rowTitle} dir="auto">
                {row.change.title}
              </span>
              {row.proposal.person ? (
                <Avatar size="sm">
                  <AvatarFallback>
                    {row.proposal.person.initials}
                  </AvatarFallback>
                </Avatar>
              ) : (
                <AgentMark
                  name={row.proposal.agent}
                  bareName={row.proposal.bareAgentName}
                  harness={row.proposal.harness}
                  badge="corner"
                  hideName
                  nested
                />
              )}
            </button>
          </li>
        ))}
      </ul>
      {items.some(({ proposal }) => proposal.id === current?.id) && (
        <div className={css.batch} ref={setBatchSlot} />
      )}
    </>
  );
  const alsoCount = also.length + otherWaits.length;
  const bare = empty && !alsoCount && !hiddenRules;
  // Notes alone don't earn a column; they follow the pane.
  const noQueue = erasedOnly || !rows.length;
  const singlePane =
    noQueue || (rows.length === 1 && current?.condition === "decided");
  const notes = (
    <>
      {!also.length && otherWaits.length > 0 && (
        <p className={css.note}>
          {t("web.knowledgeReview.queue.waitingOnOthers", {
            count: otherWaits.length,
          })}
        </p>
      )}
      {!!hiddenRules && (
        <p className={css.note}>
          {t("web.knowledgeReview.reviewView.hiddenRules", {
            count: hiddenRules,
          })}
        </p>
      )}
    </>
  );
  const list = (
    <div className={css.queue}>
      {you.length > 0 && (
        <section aria-labelledby={toReviewId}>
          <div className={css.queueHead}>
            <h3 id={toReviewId}>{t("web.knowledgeReview.queue.toReview")}</h3>
            <span>
              {t("web.knowledgeReview.queue.seen", {
                seen: you.filter(({ key }) => seen.has(key)).length,
                total: you.length,
              })}
            </span>
          </div>
          {section(you)}
        </section>
      )}
      {own.length > 0 && (
        <section aria-labelledby={fromYouId}>
          <h3 className={css.fromYou} id={fromYouId}>
            {t("web.knowledgeReview.queue.fromYou")}
          </h3>
          {section(own)}
        </section>
      )}
      {also.length > 0 && (
        <Disclosure defaultOpen={first?.proposal.group === "also"}>
          <DisclosureTrigger className={css.also} variant="detail">
            {t("web.knowledgeReview.queue.waitingOnOthers", {
              count: alsoCount,
            })}
          </DisclosureTrigger>
          <DisclosurePanel>
            {section(also)}
            {otherWaits.length > 0 && (
              <p className={css.note}>
                {t("web.knowledgeReview.queue.moreWaitingOnOthers", {
                  count: otherWaits.length,
                })}
              </p>
            )}
          </DisclosurePanel>
        </Disclosure>
      )}
      {notes}
    </div>
  );
  const pane = current && revision && (
    <FocusedReview
      key={viewStateKey(current.id, Boolean(current.erasure))}
      proposal={
        (!canWrite || paneReadOnly) &&
        !current.erasure &&
        current.condition !== "decided"
          ? { ...current, condition: "viewer" }
          : current
      }
      activeChangeId={activeChange}
      queued={rows.some(({ proposal }) => proposal.id === current.id)}
      onSelectChange={(change) => {
        leaveChange();
        setSelected({ proposal: current.id, change });
      }}
      batchSlot={batchSlot}
      footnote={
        noQueue && (otherWaits.length || hiddenRules) ? notes : undefined
      }
      writesClosed={paneReadOnly}
      decisionsSuspended={decisionLocked?.(current, activeChange)}
      onDeclineDraftChange={(written) => {
        setDeclineDraft((previous) => {
          if (written)
            return previous?.proposal.id === current.id
              ? previous
              : { proposal: current, wasReadOnly: paneReadOnly };
          return previous?.proposal.id === current.id ? undefined : previous;
        });
      }}
      decisions={decisions}
      completedAction={
        proposalActions ? proposalActions(current) : completedAction
      }
      renderChangeAction={renderChangeAction}
      paneRef={paneRef}
      comments={currentComments}
      onCommentsOpenChange={onCommentsOpenChange}
      onDismissCommentLink={onDismissCommentLink}
      phone={phone}
      opening={{
        ...(revision === openingRevision ? opening : {}),
        viewed: current.changes
          .filter((change) => seen.has(reviewChangeKey(current.id, change)))
          .map(({ id }) => id),
      }}
      context={reviewContext(current)}
      onViewedChange={(ids) => {
        const keys = current.changes
          .filter(({ id }) => ids.includes(id))
          .map((change) => reviewChangeKey(current.id, change));
        setSeen((previous) =>
          keys.every((key) => previous.has(key))
            ? previous
            : new Set([...previous, ...keys]),
        );
      }}
      editOnApprove={editOnApprove}
      onEditFirst={onEditFirst}
      approveAll={approveAll}
      onEntry={onEntry}
      onBack={backFromReview}
      focusOnOpen={focusPane}
      onDecision={(id, decision, commentsOpen) => {
        setSelected({ proposal: current.id, change: id });
        // Leaving the proposal would close its open thread.
        if (!commentsOpen) advanceAfter(current.id, [id]);
        settle(current, { [id]: decision });
      }}
      onTakeBack={onTakeBack && takeBack}
      onNotMe={onNotMe}
      // The phone's pane covers the page's line.
      outcome={phone ? (refusal ?? outcome) : undefined}
      formOutcome={refusal ?? outcome}
      onApproveAll={(results) => {
        setSelected({ proposal: current.id, change: activeChange });
        advanceAfter(current.id, Object.keys(results));
        settle(current, results);
      }}
    />
  );
  return (
    <article
      ref={page}
      className={css.page}
      data-review-view=""
      data-empty={empty || undefined}
      data-bare={bare || undefined}
      data-page-column="library"
      data-phone={phone || undefined}
    >
      {phone && !bare && (
        <Button
          className={css.back}
          variant="ghost"
          leadingIcon={ArrowLeft}
          onClick={onBack}
        >
          {t("web.knowledgeReview.reviewView.backToKnowledge")}
        </Button>
      )}
      {phone && !bare ? (
        <h2 className={css.title} ref={pageHeading} tabIndex={-1}>
          {t("web.knowledgeReview.reviewView.title")}
        </h2>
      ) : (
        <VisuallyHidden render={<h2 ref={pageHeading} tabIndex={-1} />}>
          {t("web.knowledgeReview.reviewView.title")}
        </VisuallyHidden>
      )}
      <OutcomeLine outcome={refusal ?? outcome} />
      {current && signal?.(current)}
      {empty ? (
        <>
          <PageListState
            title={t("web.knowledgeReview.reviewView.emptyTitle")}
            line={t("web.knowledgeReview.reviewView.emptyLine")}
            action={
              phone && !bare
                ? undefined
                : {
                    label: t("web.knowledgeReview.reviewView.backToKnowledge"),
                    onClick: onBack,
                  }
            }
          />
          {!bare && list}
        </>
      ) : (
        <div className={css.sheet} data-single={singlePane || undefined}>
          {!phone && (
            <Spine
              folder={{
                id: "knowledge",
                name: t("web.knowledge.name"),
                hue: "rules",
              }}
              depth={0}
              onOpen={onBack}
            />
          )}
          {!noQueue && list}
          {pane && (
            <div className={css.pane}>
              {pane}
              {noQueue && notes}
            </div>
          )}
        </div>
      )}
    </article>
  );
}
