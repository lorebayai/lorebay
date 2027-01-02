"use client";

import { personFirstName } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Check, Ellipsis, GitCompare } from "lucide-react";
import {
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import { ReasonField } from "../../../patterns/reason-field";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { DialogFooter } from "../../../primitives/dialog";
import { Field, FieldLabel } from "../../../primitives/field";
import { IconButton } from "../../../primitives/icon-button";
import { Input } from "../../../primitives/input";
import { Link } from "../../../primitives/link";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import { AgentMark, type AgentMarkProps } from "../../shared/agent-mark";
import { AgentQuote } from "../../shared/agent-quote";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import {
  checkEffect,
  ProposalCheckPreview,
  ProposalFieldTable,
  type ProposalChange,
  type ProposalCheckCount,
} from "./proposal-card-detail";
import styles from "./proposal-card.module.css";

const holdMilliseconds = 10_000;

type ProposalAgent = Pick<
  AgentMarkProps,
  "name" | "letter" | "tone" | "harness" | "provenance" | "sponsor" | "viewer"
>;

interface ProposalContext {
  agent: ProposalAgent;
  goal: string;
  decider: string;
  forViewer?: boolean;
  rationale: string;
  baseVersion: number;
}

export interface GoalProposal extends ProposalContext {
  id: string;
  revision: string;
  space: string;
  age: string;
  change: ProposalChange;
  checks: ProposalCheckCount;
}

export interface ProposalRedline extends ProposalContext {
  checkKey: string;
  impact: "easier" | "harder";
  words: readonly { id: string; text: string; kind?: "added" | "removed" }[];
  clearsBy: string;
}

export type ProposalApproval = {
  kind: "approved";
  id: string;
  revision: string;
  baseVersion: number;
  version: number;
  edits?: { deadline: string; check: string };
};

export type ProposalDecision =
  | ProposalApproval
  | {
      kind: "declined";
      id: string;
      revision: string;
      baseVersion: number;
      reason: string;
    };

type DraftMode = "waiting" | "edit" | "decline";
type Receipt = { by: string; date: string };

type FieldTableProps = {
  variant?: "field-table";
  proposal: GoalProposal;
  /** The revision available to reread and the goal's version at decision time. */
  activeRevision: string;
  activeGoalVersion: number;
  receipt: Receipt;
  outcome?: "no-change" | "approved" | "declined";
  initialView?: DraftMode | "preview";
  declinePlaceholder?: string;
  onReadLatest?: () => void;
  onDismiss?: () => void;
  /** Receives an approval after ten seconds, or a reasoned decline immediately. */
  onDecision: (decision: ProposalDecision) => void;
};

type SentenceProps = {
  variant: "sentence" | "phone";
  proposal: GoalProposal;
  /** Compact actions delegate the decision flow to the host. */
  actions?: {
    activeRevision: string;
    activeGoalVersion: number;
    onApprove: (approval: ProposalApproval) => void;
    onEdit?: () => void;
    onDecline: () => void;
  };
};

export type ProposalCardProps = Omit<PartProps<"section">, "children"> &
  (
    | FieldTableProps
    | SentenceProps
    | { variant: "redline"; proposal: ProposalRedline }
  );

function approvalFor(proposal: GoalProposal): ProposalApproval {
  return {
    kind: "approved",
    id: proposal.id,
    revision: proposal.revision,
    baseVersion: proposal.baseVersion,
    version: proposal.baseVersion + 1,
  };
}

function ProposalQuote({
  proposal,
  label,
}: {
  proposal: ProposalContext;
  label?: string;
}) {
  const { name, letter, tone, harness } = proposal.agent;
  return (
    <AgentQuote
      agent={{ name, letter, tone, harness }}
      text={proposal.rationale}
      label={label}
      variant="reason"
    />
  );
}

function ProposalHeader({
  proposal,
  state = "waiting",
  actions,
}: {
  proposal: GoalProposal | ProposalRedline;
  state?: StatusState<"request">;
  actions?: ReactNode;
}) {
  const t = useTranslations();
  const redline = "words" in proposal;
  const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  return (
    <header className={styles.head}>
      <div className={styles.attribution}>
        <AgentMark {...proposal.agent} />
        <StatusLabel
          object="request"
          state={state}
          who={proposal.decider}
          viewer={proposal.forViewer ? proposal.decider.trim() : undefined}
        />
        {actions}
      </div>
      <h3 className={styles.title} data-proposal-focus="title" tabIndex={-1}>
        {redline
          ? t.rich("ui.goalCards.proposalCard.changeTitleCheck", {
              goal: proposal.goal,
              checkKey: proposal.checkKey,
              v: bdi,
            })
          : t.rich("ui.goalCards.proposalCard.changeTitle", {
              goal: proposal.goal,
              v: bdi,
            })}
      </h3>
      <p className={styles.meta}>
        {redline
          ? t("ui.goalCards.proposalCard.metaRedline", {
              version: String(proposal.baseVersion),
              impact: proposal.impact,
            })
          : t.rich("ui.goalCards.proposalCard.metaProposal", {
              version: String(proposal.baseVersion),
              space: proposal.space,
              age: proposal.age,
              v: bdi,
            })}
      </p>
    </header>
  );
}

function ProposalMenu({
  onEdit,
  disabled,
}: {
  onEdit: () => void;
  disabled?: boolean;
}) {
  const t = useTranslations();
  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            className={styles.more}
            icon={Ellipsis}
            label={t("ui.goalCards.proposalCard.moreActions")}
            data-proposal-focus="edit"
            disabled={disabled}
          />
        }
      />
      <MenuContent align="end">
        <MenuItem value="edit" onSelect={onEdit}>
          {t("ui.goalCards.proposalCard.editThenApprove")}
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}

function Sentence({ proposal, variant, actions }: SentenceProps) {
  const t = useTranslations();
  const formats = useFormats();
  const approval = approvalFor(proposal);
  const active =
    !actions ||
    (actions.activeRevision === proposal.revision &&
      actions.activeGoalVersion === proposal.baseVersion);
  return (
    <Card
      className={styles.card}
      data-phone={variant === "phone" || undefined}
      data-ends-as-dialog=""
    >
      <ProposalHeader
        proposal={proposal}
        actions={
          actions?.onEdit && (
            <ProposalMenu onEdit={actions.onEdit} disabled={!active} />
          )
        }
      />
      <p className={styles.sentence}>
        {t.rich("ui.goalCards.proposalCard.sentence", {
          before: proposal.change.deadline.before,
          after: proposal.change.deadline.after,
          checkKey: proposal.change.check.key,
          checkText: proposal.change.check.text,
          b: (chunks) => <b>{chunks}</b>,
          mono: (chunks) => <span className={styles.mono}>{chunks}</span>,
          v: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
      <ProposalQuote proposal={proposal} />
      <p className={styles.sentence}>
        <b>
          {checkEffect(
            t,
            formats,
            proposal.change.check.key,
            proposal.checks,
            true,
          )}
        </b>
      </p>
      <DialogFooter data-sheet={variant === "phone" || undefined}>
        <Button
          variant="secondary"
          inert={!actions}
          disabled={!active}
          onClick={actions?.onDecline}
        >
          {t("ui.goalCards.proposalCard.declineEllipsis")}
        </Button>
        <Button
          inert={!actions}
          variant="primary"
          disabled={!active}
          onClick={
            actions &&
            (() => {
              actions.onApprove(approval);
            })
          }
        >
          {t("ui.goalCards.proposalCard.approveVersion", {
            version: String(approval.version),
          })}
        </Button>
      </DialogFooter>
    </Card>
  );
}

function Redline({ proposal }: { proposal: ProposalRedline }) {
  const t = useTranslations();
  return (
    <Card className={styles.card}>
      <ProposalHeader proposal={proposal} />
      <p className={styles.redline}>
        {proposal.words.map(({ id, text, kind }) =>
          kind === "added" ? (
            <ins key={id}>
              {t.rich("ui.goalCards.proposalCard.addedWord", {
                text,
                sr: (chunks) => <VisuallyHidden>{chunks}</VisuallyHidden>,
              })}
            </ins>
          ) : kind === "removed" ? (
            <del key={id}>
              {t.rich("ui.goalCards.proposalCard.removedWord", {
                text,
                sr: (chunks) => <VisuallyHidden>{chunks}</VisuallyHidden>,
              })}
            </del>
          ) : (
            <span key={id}>{text}</span>
          ),
        )}
      </p>
      <ProposalQuote proposal={proposal} />
      <p className={styles.sentence}>
        {t.rich("ui.goalCards.proposalCard.clears", {
          agent: proposal.clearsBy,
          checkKey: proposal.checkKey,
          v: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
      <p className={styles.meta}>
        {t.rich("ui.goalCards.proposalCard.decider", {
          decider: personFirstName(proposal.decider),
          v: (chunks) => <bdi>{chunks}</bdi>,
        })}
      </p>
    </Card>
  );
}

type FormProps = {
  proposal: GoalProposal;
  version: string;
  canDecide: boolean;
  onCancel: () => void;
} & (
  | {
      kind: "edit";
      onSubmit: (edits: NonNullable<ProposalApproval["edits"]>) => void;
    }
  | {
      kind: "decline";
      placeholder?: string;
      onSubmit: (reason: string) => void;
    }
);

function ProposalForm(props: FormProps) {
  const t = useTranslations();
  const { proposal, version, canDecide, onCancel } = props;
  const [deadline, setDeadline] = useState(proposal.change.deadline.after);
  const [check, setCheck] = useState(proposal.change.check.text);
  const [reason, setReason] = useState("");
  const edit = props.kind === "edit";
  const canSubmit =
    canDecide && (edit ? deadline.trim() && check.trim() : reason.trim());

  return (
    <form
      noValidate
      className={styles.form}
      onSubmit={(event) => {
        event.preventDefault();
        if (!canSubmit) return;
        if (props.kind === "edit") {
          props.onSubmit({ deadline, check });
        } else {
          props.onSubmit(reason.trim());
        }
      }}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !event.nativeEvent.isComposing) {
          event.preventDefault();
          event.stopPropagation();
          onCancel();
        }
      }}
    >
      {edit ? (
        <div className={styles.editFields}>
          <Field name="deadline">
            <FieldLabel>{t("ui.goalCards.proposalCard.deadline")}</FieldLabel>
            <Input
              dir="ltr"
              data-proposal-focus="editor"
              className={styles.mono}
              value={deadline}
              onValueChange={setDeadline}
            />
          </Field>
          <Field name="check">
            <FieldLabel>{proposal.change.check.key}</FieldLabel>
            <Input dir="auto" value={check} onValueChange={setCheck} />
          </Field>
        </div>
      ) : (
        <ReasonField
          className={styles.reason}
          variant="required"
          label={t("ui.goalCards.proposalCard.whyDecline", {
            agent: proposal.agent.name,
          })}
          placeholder={props.placeholder}
          hint={t("ui.goalCards.proposalCard.reasonNeeded")}
          options={[]}
          value={{ selectedId: null, text: reason }}
          onValueChange={({ text }) => {
            setReason(text);
          }}
        />
      )}
      <DialogFooter>
        <Button onClick={onCancel}>
          {t("ui.goalCards.proposalCard.cancel")}
        </Button>
        <Button type="submit" variant="primary" disabled={!canSubmit}>
          {edit
            ? t("ui.goalCards.proposalCard.approveWithEdits", { version })
            : t("ui.goalCards.proposalCard.declineWithReason")}
        </Button>
      </DialogFooter>
    </form>
  );
}

type Draft =
  | { kind: DraftMode | "preview" }
  | { kind: "held"; decision: ProposalApproval; deadline: number }
  | { kind: "approved"; decision: ProposalApproval }
  | { kind: "declined" };

type ProposalAnnouncement =
  | { kind: "held"; version: number }
  | { kind: "recorded" | "undone" | "declined" };

function FieldTable({
  proposal,
  activeRevision,
  activeGoalVersion,
  receipt,
  outcome,
  initialView,
  declinePlaceholder,
  onReadLatest,
  onDismiss,
  onDecision,
}: FieldTableProps) {
  const t = useTranslations();
  const [draft, setDraft] = useState<Draft>({ kind: initialView ?? "waiting" });
  const [gate, setGate] = useState({
    revision: proposal.revision,
    baseVersion: proposal.baseVersion,
    activeRevision,
    activeGoalVersion,
    outcome,
  });
  const [announcement, setAnnouncement] = useState<ProposalAnnouncement | null>(
    null,
  );
  const root = useRef<HTMLDivElement>(null);
  const focusTarget = useRef<string>(undefined);
  const hadFocus = useRef(false);
  const heldApproval = useRef<ProposalApproval>(undefined);
  const changed = proposal.revision !== activeRevision;
  const stale = proposal.baseVersion !== activeGoalVersion;
  const ready = !stale && !changed && !outcome;
  const initial = approvalFor(proposal);
  const approvalKept =
    draft.kind === "approved" &&
    draft.decision.revision === proposal.revision &&
    draft.decision.baseVersion === proposal.baseVersion &&
    (outcome === undefined || outcome === "approved");
  const nextVersion = String(initial.version);

  if (
    gate.revision !== proposal.revision ||
    gate.baseVersion !== proposal.baseVersion ||
    gate.activeRevision !== activeRevision ||
    gate.activeGoalVersion !== activeGoalVersion ||
    gate.outcome !== outcome
  ) {
    setGate({
      revision: proposal.revision,
      baseVersion: proposal.baseVersion,
      activeRevision,
      activeGoalVersion,
      outcome,
    });
    // The active goal version may advance before the host acknowledges approval.
    if (!approvalKept) {
      setDraft({ kind: "waiting" });
      setAnnouncement(null);
    }
  }

  function focus(selector: string) {
    root.current?.querySelector<HTMLElement>(selector)?.focus();
  }

  function transition(
    next: Draft,
    target?: string,
    nextAnnouncement: ProposalAnnouncement | null = null,
  ) {
    focusTarget.current = target;
    setDraft(next);
    setAnnouncement(nextAnnouncement);
  }

  function approve(edits?: ProposalApproval["edits"]) {
    if (!ready || draft.kind === "held") return;
    const decision = edits ? { ...initial, edits } : initial;
    heldApproval.current = decision;
    transition(
      { kind: "held", decision, deadline: Date.now() + holdMilliseconds },
      "undo",
      { kind: "held", version: decision.version },
    );
  }

  const commit = useEffectEvent((decision: ProposalApproval) => {
    if (!ready || heldApproval.current !== decision) return;
    heldApproval.current = undefined;
    const undoFocused = root.current?.querySelector(
      '[data-proposal-focus="undo"]:focus',
    );
    transition(
      { kind: "approved", decision },
      undoFocused ? "result" : undefined,
      {
        kind: "recorded",
      },
    );
    onDecision(decision);
  });

  useLayoutEffect(() => {
    if (!ready || draft.kind !== "held") return;
    const timer = window.setTimeout(
      () => {
        commit(draft.decision);
      },
      Math.max(0, draft.deadline - Date.now()),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [draft, ready]);

  useLayoutEffect(() => {
    const target = focusTarget.current;
    focusTarget.current = undefined;
    if (target === "reason") focus("textarea");
    else if (target) focus(`[data-proposal-focus="${target}"]`);

    const surface = root.current;
    if (
      surface &&
      hadFocus.current &&
      surface.ownerDocument.activeElement === surface.ownerDocument.body
    ) {
      const replacement = surface.querySelector<HTMLElement>(
        '[data-proposal-focus="reread"]:not(:disabled), [data-proposal-focus="result"], [data-proposal-focus="approve"]:not(:disabled)',
      );
      if (replacement) replacement.focus();
      else focus("[data-proposal-focus='title']");
    }
  }, [draft, gate]);

  const editing = draft.kind === "edit" || draft.kind === "decline";
  const mode =
    outcome === "approved" || outcome === "declined"
      ? outcome
      : stale && !approvalKept
        ? "stale"
        : changed
          ? editing
            ? draft.kind
            : "waiting"
          : (outcome ?? draft.kind);
  const state =
    mode === "held" || mode === "approved"
      ? "approved"
      : mode === "stale" || mode === "declined"
        ? mode
        : "waiting";
  const approved =
    draft.kind === "held" || draft.kind === "approved"
      ? draft.decision
      : initial;
  const renderedChange =
    approved.edits && state === "approved"
      ? {
          deadline: {
            ...proposal.change.deadline,
            after: approved.edits.deadline,
          },
          check: { ...proposal.change.check, text: approved.edits.check },
        }
      : proposal.change;

  const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;
  let content: ReactNode;
  if (mode === "no-change") {
    content = (
      <>
        <div className={styles.effect}>
          <p>
            {t("ui.goalCards.proposalCard.noChange", {
              version: String(proposal.baseVersion),
            })}
          </p>
        </div>
        <DialogFooter>
          <Button disabled={!onDismiss} onClick={onDismiss}>
            {t("ui.goalCards.proposalCard.dismiss")}
          </Button>
        </DialogFooter>
      </>
    );
  } else if (mode === "stale") {
    content = (
      <>
        <ProposalFieldTable change={proposal.change} />
        <p className={styles.result}>
          {t.rich("ui.goalCards.proposalCard.stale", {
            goal: proposal.goal,
            version: String(activeGoalVersion),
            v: bdi,
          })}
        </p>
      </>
    );
  } else if (state === "approved" || state === "declined") {
    const approvedVersion = String(approved.version);
    content = (
      <>
        <ProposalFieldTable change={renderedChange} />
        {mode === "held" ? (
          <div className={styles.held}>
            <span className={styles.heldMark}>
              <Icon icon={Check} />
            </span>
            <strong>
              {t.rich("ui.goalCards.proposalCard.heldSummary", {
                version: approvedVersion,
                by: receipt.by,
                date: receipt.date,
                v: bdi,
              })}
            </strong>
            <Link
              className={styles.undo}
              render={
                <button
                  type="button"
                  data-proposal-focus="undo"
                  onClick={() => {
                    if (
                      draft.kind !== "held" ||
                      heldApproval.current !== draft.decision ||
                      Date.now() >= draft.deadline
                    )
                      return;
                    heldApproval.current = undefined;
                    transition(
                      { kind: "waiting" },
                      draft.decision.edits ? "edit" : "approve",
                      { kind: "undone" },
                    );
                  }}
                />
              }
            >
              {t("ui.goalCards.proposalCard.undo")}
            </Link>
            <span className={styles.timer} aria-hidden="true">
              <span />
            </span>
          </div>
        ) : (
          <p
            className={styles.result}
            data-proposal-focus="result"
            tabIndex={-1}
          >
            {state === "approved"
              ? t.rich("ui.goalCards.proposalCard.approvedResult", {
                  version: approvedVersion,
                  by: receipt.by,
                  date: receipt.date,
                  b: (chunks) => <b>{chunks}</b>,
                  v: bdi,
                })
              : t.rich("ui.goalCards.proposalCard.declinedResult", {
                  by: receipt.by,
                  date: receipt.date,
                  agent: proposal.agent.name,
                  v: bdi,
                })}
          </p>
        )}
      </>
    );
  } else {
    content = (
      <>
        {changed && (
          <div className={styles.banner}>
            <span role="status">
              {t.rich("ui.goalCards.proposalCard.changedBanner", {
                agent: proposal.agent.name,
                b: (chunks) => <b>{chunks}</b>,
                v: bdi,
              })}
            </span>
            <Button
              className={styles.smallButton}
              size="sm"
              data-proposal-focus="reread"
              disabled={!onReadLatest}
              onClick={onReadLatest}
            >
              {t("ui.goalCards.proposalCard.readLatest")}
            </Button>
          </div>
        )}
        <ProposalFieldTable change={proposal.change} />
        <ProposalQuote
          proposal={proposal}
          label={t("ui.goalCards.proposalCard.why")}
        />
        <ProposalCheckPreview
          key={mode}
          checkKey={proposal.change.check.key}
          checks={proposal.checks}
          defaultOpen={mode === "preview"}
        />
        {mode === "edit" ? (
          <ProposalForm
            kind="edit"
            proposal={proposal}
            version={nextVersion}
            canDecide={ready}
            onSubmit={approve}
            onCancel={() => {
              transition({ kind: "waiting" }, "edit");
            }}
          />
        ) : mode === "decline" ? (
          <ProposalForm
            kind="decline"
            proposal={proposal}
            version={nextVersion}
            canDecide={ready}
            placeholder={declinePlaceholder}
            onSubmit={(reason) => {
              if (!ready) return;
              transition({ kind: "declined" }, "result", { kind: "declined" });
              onDecision({
                kind: "declined",
                id: proposal.id,
                revision: proposal.revision,
                baseVersion: proposal.baseVersion,
                reason,
              });
            }}
            onCancel={() => {
              transition({ kind: "waiting" }, "decline");
            }}
          />
        ) : (
          <DialogFooter>
            <Button
              data-proposal-focus="decline"
              onClick={() => {
                transition({ kind: "decline" }, "reason");
              }}
            >
              {t("ui.goalCards.proposalCard.declineEllipsis")}
            </Button>
            <Button
              data-proposal-focus="approve"
              variant="primary"
              disabled={!ready}
              onClick={() => {
                approve();
              }}
            >
              {t("ui.goalCards.proposalCard.approveVersion", {
                version: nextVersion,
              })}
            </Button>
          </DialogFooter>
        )}
      </>
    );
  }

  const announcementText = !announcement
    ? ""
    : announcement.kind === "held"
      ? t("ui.goalCards.proposalCard.heldAnnouncement", {
          version: String(announcement.version),
        })
      : announcement.kind === "recorded"
        ? t("ui.goalCards.proposalCard.recordedAnnouncement")
        : announcement.kind === "undone"
          ? t("ui.goalCards.proposalCard.undoneAnnouncement")
          : t("ui.goalCards.proposalCard.declinedAnnouncement");

  return (
    <Card
      className={styles.card}
      data-ends-as-dialog=""
      ref={root}
      data-stale={state === "stale" || undefined}
      onFocusCapture={() => {
        hadFocus.current = true;
      }}
      onBlurCapture={(event) => {
        if (
          event.relatedTarget &&
          !event.currentTarget.contains(event.relatedTarget)
        )
          hadFocus.current = false;
      }}
    >
      <ProposalHeader
        proposal={proposal}
        state={state}
        actions={
          (mode === "waiting" || mode === "preview") && (
            <ProposalMenu
              onEdit={() => {
                transition({ kind: "edit" }, "editor");
              }}
            />
          )
        }
      />
      {content}
      <VisuallyHidden role="status">{announcementText}</VisuallyHidden>
    </Card>
  );
}

function ProposalSurface({
  variant,
  body,
  render,
  className,
  ...props
}: Omit<PartProps<"section">, "children"> & {
  variant: NonNullable<ProposalCardProps["variant"]>;
  body: ReactNode;
}) {
  const t = useTranslations();
  return renderElement(
    "section",
    mergeProps(
      {
        className: partClassName(styles.root, className),
        "data-variant": variant,
        children: (
          <Tray render={<div />}>
            <TrayHeader
              icon={GitCompare}
              heading={
                <h2>
                  {variant === "redline"
                    ? t("ui.goalCards.proposalCard.headingRedline")
                    : t("ui.goalCards.proposalCard.headingDecision")}
                </h2>
              }
            />
            {body}
          </Tray>
        ),
      },
      props,
    ),
    render,
  );
}

export function ProposalCard(props: ProposalCardProps) {
  if (props.variant === "redline") {
    const { variant, proposal, ...surface } = props;
    return (
      <ProposalSurface
        {...surface}
        variant={variant}
        body={<Redline proposal={proposal} />}
      />
    );
  }

  if ("activeRevision" in props) {
    const {
      variant = "field-table",
      proposal,
      activeRevision,
      activeGoalVersion,
      receipt,
      outcome,
      initialView,
      declinePlaceholder,
      onReadLatest,
      onDismiss,
      onDecision,
      ...surface
    } = props;
    return (
      <ProposalSurface
        {...surface}
        variant={variant}
        body={
          <FieldTable
            key={proposal.id}
            proposal={proposal}
            activeRevision={activeRevision}
            activeGoalVersion={activeGoalVersion}
            receipt={receipt}
            outcome={outcome}
            initialView={initialView}
            declinePlaceholder={declinePlaceholder}
            onReadLatest={onReadLatest}
            onDismiss={onDismiss}
            onDecision={onDecision}
          />
        }
      />
    );
  }

  const { variant, proposal, actions, ...surface } = props;
  return (
    <ProposalSurface
      {...surface}
      variant={variant}
      body={
        <Sentence proposal={proposal} variant={variant} actions={actions} />
      }
    />
  );
}
