"use client";

import type { SceneNavigation } from "../shell/route-navigation";
import type { DecisionReview } from "../api/decision-review";
import type { DropPreviewEffects } from "../api/goals";
import type { BoundRequestAuthority } from "../views/spaces/requests/step-up/model";
import type { GoalConfirmation } from "../api/goal-confirmation";
import { everySurface } from "./frame";
import { copyText } from "../shell/copy-text";

import { AgentMark } from "@lorebay/ui/agent-mark";
import { Button } from "@lorebay/ui/button";
import { agent, longUploadStem, world } from "@lorebay/ui/story-data";
import { useContext, useEffect, useState, type ReactNode } from "react";
import { UPLOAD_PART_BYTES } from "../api/files";
import type { InlineUploadState } from "../views/spaces/tasks/task-page/add-file";
import { ChangeCardView } from "../views/spaces/goals/change-card/change-card-view";
import {
  CheckThisView,
  type CheckFinding,
} from "../views/spaces/goals/check-this/check-this-view";
import { ConfirmAchievedView } from "../views/spaces/goals/confirm-achieved/confirm-achieved-view";
import { ReasonDecision } from "../views/spaces/goals/confirm-achieved/reason-decision";
import {
  MakeRepeat,
  OfferOwnership,
  StopGoalWork,
} from "../views/spaces/goals/goal-page/goal-actions";
import { GoalChangeReviewDialog } from "../views/spaces/goals/goal-page/goal-change-review-dialog";
import { GoalDropDialogView } from "../views/spaces/goals/goal-page/goal-drop-dialog";
import {
  Cancel,
  DecisionShell,
} from "../views/spaces/goals/decision-shell/decision-shell";
import {
  money,
  type GoalCheck,
  type GoalDialog,
} from "../views/spaces/goals/goal-page/goal-model";
import { NewGoalView } from "../views/spaces/goals/new-goal/new-goal-view";
import {
  cadences,
  GoalSetupView,
} from "../views/spaces/goals/new-goal/goal-setup-view";
import {
  goalEditCheckRecords,
  goalProofWords,
  GoalTermsOwner,
  type SavedGoalTerms,
} from "./goal-findings";
import { PaymentReview } from "../views/spaces/goals/goals-list/payment-review";
import { RequestReview } from "../views/spaces/requests/waiting-on-you/request-review";
import type { Decide, Request } from "../views/spaces/requests/request";
import { checkFindingAccess, goalSample, proposedChange } from "./goal";
import { quotedWords } from "./goal-words";
import { proposalCheckProof, type RecordedProposal } from "./goal-proposals";

export type GoalSampleDialog =
  GoalDialog | { kind: "payment"; checkId?: never };

export function startDialog(state: string): GoalSampleDialog | undefined {
  if (state.startsWith("check-"))
    return {
      kind: "check",
      checkId: state.includes("target")
        ? "C-4"
        : state.includes("judgment")
          ? "C-3"
          : state === "check-refused"
            ? "C-2"
            : "C-1",
    };
  if (
    [
      "change-fresh",
      "change-stale",
      "change-revised",
      "proposal-dialog",
    ].includes(state)
  )
    return { kind: "change" };
  if (state === "confirm-sheet") return { kind: "confirm" };
  if (state === "review-sheet") return { kind: "review" };
  if (state === "payment" || state === "decline-payment")
    return { kind: "payment" };
  if (state === "not-yet") return { kind: "not-yet" };
  if (state === "stop-sponsor") return { kind: "stop" };
  switch (state) {
    case "drop-dialog":
    case "drop-preview-full":
    case "drop-preview-empty":
    case "drop-preview-error":
    case "drop-version-changed":
      return { kind: "drop" };
    case "stop-dialog":
      return { kind: "stop" };
    case "offer-dialog":
      return { kind: "offer" };
    case "repeat-dialog":
      return { kind: "make-repeat" };
    case "edit-dialog":
    case "edit-review":
    case "edit-settings":
    case "edit-stale":
      return { kind: "edit" };
    default:
      return undefined;
  }
}

const today = "2026-11-25";
const contextFor = (sample: ReturnType<typeof goalSample>) =>
  `${sample.key} ${sample.title}`;
const formErrors = {
  checks: "Add at least one check.",
};

function DropDialogStory({
  goalTitle,
  effects,
  initialReason = "",
  previewError,
  changedNotice,
  phone,
  onClose,
  onConfirm,
}: {
  goalTitle: string;
  effects?: DropPreviewEffects;
  initialReason?: string;
  previewError?: string;
  changedNotice?: string;
  phone: boolean;
  onClose: () => void;
  onConfirm: (reason: string) => void;
}) {
  const [reason, setReason] = useState(initialReason);
  return (
    <GoalDropDialogView
      goalTitle={goalTitle}
      reason={reason}
      onReasonChange={setReason}
      effects={effects}
      previewError={previewError}
      changedNotice={changedNotice}
      onRetryPreview={previewError ? onClose : undefined}
      phone={phone}
      onClose={onClose}
      onConfirm={() => {
        onConfirm(reason);
      }}
    />
  );
}

interface GoalDecisionStoryProps {
  state: string;

  phone: boolean;
  create?: boolean;
  dialog?: GoalSampleDialog;
  scope: SceneNavigation;
  goalId: string;
  sample: ReturnType<typeof goalSample>;
  proposal?: RecordedProposal;
  navigation?: ReactNode;
  request?: Request;
  confirmationRequest?: {
    id: string;
    revision: number;
    preview: GoalConfirmation;
  };
  chatHint?: string;
  onClose: () => void;
  onSave: (draft: SavedGoalTerms) => void;
  onFind: (finding: CheckFinding) => void;
  onAchieve: (
    reviewedChecks: readonly GoalCheck[],
    checked: readonly string[],
  ) => void;
  onReason: (action: "drop" | "not-yet", reason: string) => void;
  onOffer: (name: string) => void;
  onChange: (edits?: {
    checkId: string;
    wordingVersion: string;
    wording: string;
    due: string;
  }) => void;
  onRequest: Decide;
  onStop: () => void;
}

function checkFileFixture(state: string):
  | {
      file: File;
      upload: InlineUploadState;
      note: string;
      verdict: "passed";
    }
  | undefined {
  const sampleFile = (name: string, size: number) =>
    Object.defineProperty(new File(["sample"], name), "size", { value: size });
  const note = "All eight draft assets checked against the launch checklist.";
  switch (state) {
    case "check-file-chosen":
      return {
        file: sampleFile("signed-catering-quote.pdf", 2_400_000),
        upload: { phase: "chosen", received: 0 },
        note,
        verdict: "passed",
      };
    case "check-file-sending":
      return {
        file: sampleFile("launch-venue-floorplan.jpg", 2_400_000),
        upload: { phase: "sending", received: 0 },
        note,
        verdict: "passed",
      };
    case "check-file-progress":
      return {
        file: sampleFile("signed-catering-quote.pdf", UPLOAD_PART_BYTES * 3),
        upload: { phase: "sending", received: UPLOAD_PART_BYTES * 2 },
        note,
        verdict: "passed",
      };
    case "check-file-network":
      return {
        file: sampleFile("signed-catering-quote.pdf", UPLOAD_PART_BYTES * 3),
        upload: {
          phase: "failed",
          received: UPLOAD_PART_BYTES,
          code: "network",
        },
        note,
        verdict: "passed",
      };
    case "check-file-failed":
      return {
        file: sampleFile("launch-venue-floorplan.jpg", 2_400_000),
        upload: { phase: "failed", received: 0 },
        note,
        verdict: "passed",
      };
    case "check-file-too-big":
      return {
        file: sampleFile("launch-film.mov", 120_000_000),
        upload: { phase: "refused", received: 0, status: 413 },
        note,
        verdict: "passed",
      };
    case "check-file-long":
      return {
        file: sampleFile(`${longUploadStem}.pdf`, UPLOAD_PART_BYTES * 3),
        upload: {
          phase: "failed",
          received: UPLOAD_PART_BYTES,
          code: "network",
        },
        note,
        verdict: "passed",
      };
    default:
      return undefined;
  }
}

export function GoalDecisionStory({
  state,

  phone,
  create,
  dialog,
  scope,
  goalId,
  sample,
  proposal,
  navigation,
  request,
  confirmationRequest,
  chatHint,
  onClose,
  onSave,
  onFind,
  onAchieve,
  onReason,
  onOffer,
  onChange,
  onRequest,
  onStop,
}: GoalDecisionStoryProps) {
  const recordOwner = useContext(GoalTermsOwner);
  const [revised, setRevised] = useState(false);
  useEffect(() => {
    if (state !== "change-revised" || !dialog) return;
    const timer = window.setTimeout(() => {
      setRevised(true);
    }, 500);
    return () => {
      window.clearTimeout(timer);
    };
  }, [state, dialog]);
  const context = contextFor(sample);
  const decisionContext = navigation ? (
    <>
      {context}
      {navigation}
    </>
  ) : (
    context
  );
  const space =
    sample.spaceName ??
    world.spaces.find(({ id }) => id === sample.space)?.name ??
    "Goals";
  const agentProps = {
    name: sample.agent,
    harness: sample.source?.harness,
    nested: true,
  };
  const finalSpend = sample.spend
    ? `Final spend · ${money("en", sample.spend.used)} of ${money("en", sample.spend.limit)} · Reported by agents`
    : undefined;
  const effects = [
    `Takes ${sample.agent} off this goal · cancels 1 planned task · tells 1 working task’s agent`,
    ...(finalSpend ? [finalSpend] : []),
  ];

  if (create || dialog?.kind === "edit") {
    const close = () => {
      onClose();
    };
    const save = (draft: SavedGoalTerms) => {
      onSave(draft);
    };
    if (state === "edit-review") {
      return (
        <GoalChangeReviewDialog
          goalTitle={sample.title}
          rows={[
            {
              id: "due",
              label: "Due date",
              before: "Dec 10",
              after: "Dec 17",
              emphasis: "large",
            },
            {
              id: "check-wording",
              label: "Check",
              before: sample.checks[0]?.title ?? "",
              after: `${sample.checks[0]?.title ?? ""} (confirmed by ${sample.owner})`,
              emphasis: "words",
            },
            {
              id: "check-decider",
              label: "Who decides",
              before: sample.owner,
              after: world.people[1]?.name ?? sample.owner,
            },
            {
              id: "check-add",
              label: "New check",
              before: "",
              after: sample.checks[1]?.title ?? "",
              emphasis: "added",
            },
            ...(sample.checks[2]
              ? [
                  {
                    id: "check-remove",
                    label: "Check removed",
                    before: sample.checks[2].title,
                    after: "",
                    emphasis: "removed" as const,
                  },
                ]
              : []),
          ]}
          phone={phone}
          onBack={close}
          onConfirm={close}
        />
      );
    }
    if (dialog?.kind === "edit") {
      const initial = {
        title: sample.title,
        outcome: sample.outcome,
        due: sample.due.date,
        checks: sample.checks.map((check, index) => ({
          wording: state === "edit-settings" && index === 0 ? "" : check.title,
          proof:
            sample.editorTerms?.checks[index]?.proof ??
            (proposal && proposalCheckProof(proposal, check.id)) ??
            goalProofWords(check),
        })),
        constraints: sample.constraints,
        cadence: sample.period ?? sample.cadence,
        budget: sample.spend?.limit ?? null,
      };
      return (
        <GoalSetupView
          phone={phone}
          released={everySurface}
          today={today}
          owner={sample.owner}
          members={world.people}
          repeats={Boolean(sample.period)}
          allowRepeating={false}
          allowGates={false}
          allowOffer={false}
          fixedSchedule={Boolean(sample.period)}
          showSettings={state === "edit-settings"}
          context={sample.title}
          submitError={
            state === "edit-stale" ? (
              <>
                <span>
                  Someone changed this goal while you were editing. Your typed
                  changes are still here. Load latest replaces what you typed.
                </span>
                <Button type="button" size="touch" onClick={close}>
                  Load latest
                </Button>
              </>
            ) : undefined
          }
          serverErrors={
            state === "edit-settings"
              ? { checkErrors: { 0: "Enter the check wording." } }
              : undefined
          }
          serverErrorsVersion={state === "edit-settings" ? 1 : 0}
          initial={initial}
          onClose={close}
          onAction={(record, fields) => {
            if (!record.period && !fields.due) return;
            save({
              title: record.name,
              outcome: record.outcome,
              due: fields.due ?? initial.due,
              period: record.period,
              gate: sample.gate,
              checks: fields.checks,
              ...goalEditCheckRecords(
                sample.checks,
                record.checks,
                sample.editorTerms?.issuedCheckIds,
              ),
              constraints: record.constraints,
              cadence:
                cadences.find((word) => word === record.cadence) ?? "Weekly",
              budget: record.budget ?? null,
            });
          }}
        />
      );
    }
    return (
      <NewGoalView
        {...scope}
        phone={phone}
        today={today}
        space={space}
        showSettings={state === "new-goal-settings"}
        initialErrors={state === "new-goal-errors" ? formErrors : undefined}
        onClose={close}
        onSave={save}
      />
    );
  }
  if (!dialog) return null;
  if (dialog.kind === "payment") {
    if (!request?.amount || !request.payee) return null;
    return (
      <PaymentReview
        request={request}
        goalTitle={sample.title}
        byline={
          <AgentMark
            name={request.asker}
            harness={agent(request.asker)?.harness}
            nested
          />
        }

        phone={phone}
        initialDecline={state === "decline-payment"}
        onClose={onClose}
        onDecide={(verb, reason) => {
          void onRequest(
            verb,
            verb === "Declined" ? (reason ?? "") : (request.payee ?? ""),
          );
        }}
      />
    );
  }
  if (dialog.kind === "check") {
    const check = sample.checks.find(({ id }) => id === dialog.checkId);
    if (!check) return null;
    const access = checkFindingAccess(check, sample.reader);
    if (access === "none") return null;
    const refused = state === "check-refused";
    const readingRefused = state === "check-target-refused";
    const fileFixture = checkFileFixture(state);
    return (
      <CheckThisView
        {...scope}
        goalKey={sample.key}
        checkScope={{
          spaceId: scope.spaceId,
          goalKey: sample.key,
          checkId: check.id,
        }}
        goal={
          navigation ? (
            <>
              {sample.title}
              {navigation}
            </>
          ) : (
            sample.title
          )
        }
        check={check}
        wordingVersion={check.wordingVersion ?? "1"}
        changed={refused}
        decider={check.decider}
        canDecide={access === "decide"}
        phone={phone}
        initialNote={
          fileFixture?.note ??
          (refused
            ? "The launch checklist contains all eight draft assets."
            : readingRefused
              ? "pricing-page-load-trace.json"
              : undefined)
        }
        initialVerdict={fileFixture?.verdict}
        initialFile={fileFixture?.file}
        fileUpload={fileFixture?.upload}
        busy={fileFixture?.upload.phase === "sending"}
        error={
          readingRefused
            ? "Not recorded. A reading needs a value in ms."
            : undefined
        }
        onClose={onClose}
        onSave={onFind}
      />
    );
  }
  if (dialog.kind === "confirm" || dialog.kind === "review") {
    const revision =
      confirmationRequest?.revision ?? request?.submittedVersion ?? 1;
    const checks: GoalConfirmation["checks"] = sample.checks.flatMap<
      GoalConfirmation["checks"][number]
    >((check) => {
      if (check.state !== "claimed" && check.state !== "passed") return [];
      const source = check.by?.kind === "agent" ? check.by.name : sample.owner;
      const finding = {
        key: check.id,
        wording: quotedWords(check.title, sample.owner),
        state_line: check.summary,
        source,
      };
      const row = { label: check.finding, url: null, attached: null };
      return check.state === "claimed"
        ? [{ ...finding, state: "claimed_pass", evidence: [row] }]
        : [{ ...finding, state: "passed", evidence: [row] }];
    });
    const preview: GoalConfirmation = confirmationRequest?.preview ?? {
      revision,
      checks,
      effects,
      spend: [],
    };
    const identity = {
      spaceId: scope.spaceId,
      goalId,
      goalKey: sample.key,
      revision,
    };
    const confirmRequestId = confirmationRequest?.id ?? request?.id;
    return (
      <ConfirmAchievedView
        {...scope}
        goalKey={sample.key}
        goalId={goalId}
        subject={
          confirmRequestId
            ? { ...identity, kind: "request", requestId: confirmRequestId }
            : { ...identity, kind: "goal" }
        }
        authority={{ confirm: sample.canConfirm, notYet: sample.canConfirm }}
        context={decisionContext}
        agent={sample.agent}
        preview={preview}
        review={dialog.kind === "review"}
        phone={phone}
        onClose={onClose}
        onConfirm={({ subject, passes }) => {
          if (
            subject.goalId === goalId &&
            subject.spaceId === scope.spaceId &&
            subject.revision === revision
          )
            onAchieve(sample.checks, passes);
          return undefined;
        }}
        onNotYet={({ subject, reason }) => {
          if (
            subject.goalId === goalId &&
            subject.spaceId === scope.spaceId &&
            subject.revision === revision
          )
            onReason("not-yet", reason);
          return undefined;
        }}
      />
    );
  }
  if (dialog.kind === "not-yet")
    return (
      <ReasonDecision
        title="Not yet"
        context={context}
        phone={phone}
        label="What remains?"
        submit="Keep goal open"
        hint={`Your reason goes to ${sample.agent} at its next call.`}
        onClose={onClose}
        onSend={(reason) => {
          onReason("not-yet", reason);
        }}
      />
    );
  if (dialog.kind === "drop") {
    const full = state === "drop-preview-full";
    const empty = state === "drop-preview-empty";
    const errored = state === "drop-preview-error";
    const stale = state === "drop-version-changed";
    const dropEffects: DropPreviewEffects | undefined = errored
      ? undefined
      : empty
        ? {
            canceled_tasks: 0,
            told_tasks: 0,
            withdrawn_requests: 0,
            released_agent: null,
          }
        : {
            canceled_tasks: full || stale ? 3 : 1,
            told_tasks: full || stale ? 2 : 1,
            withdrawn_requests: full || stale ? 2 : 0,
            released_agent: sample.hasAgent ? sample.agent : null,
          };
    return (
      <DropDialogStory
        goalTitle={sample.title}
        effects={dropEffects}
        previewError={errored ? "Couldn’t check what changes." : undefined}
        changedNotice={
          stale
            ? "This goal changed just now. Look again before you drop it."
            : undefined
        }
        initialReason={
          full || stale ? "We launch with the partner plan instead" : ""
        }
        phone={phone}
        onClose={onClose}
        onConfirm={(reason) => {
          onReason("drop", reason);
        }}
      />
    );
  }
  if (dialog.kind === "make-repeat")
    return (
      <MakeRepeat
        context={sample.title}
        today={today}
        budget="$40"
        confirmationWaits
        phone={phone}
        onClose={onClose}
        onConfirm={onClose}
      />
    );
  if (dialog.kind === "offer")
    return (
      <OfferOwnership
        context={context}
        space={space}
        currentOwner={sample.owner}
        viewerOwns
        members={
          recordOwner?.offerMembers ??
          world.people.filter(
            ({ name }) =>
              [
                "Miles Carter",
                "Priya Nair",
                "Dana Brooks",
                "Elena Ortiz",
              ].includes(name) && name !== sample.owner,
          )
        }
        phone={phone}
        onClose={onClose}
        onOffer={onOffer}
      />
    );
  if (dialog.kind === "stop")
    return (
      <StopGoalWork
        context={context}
        agent={sample.agent}
        sponsor={sample.source?.sponsor ?? sample.owner}
        vendor={
          sample.source?.vendor ?? agent("Harbor")?.vendor.split(" ")[0] ?? ""
        }
        canStop={state === "stop-sponsor"}
        prompt={`Stop work on ${sample.key} ${sample.title} and report where you left it.`}
        phone={phone}
        onClose={onClose}
        onAskSponsor={onStop}
        onCopy={copyText}
      />
    );
  if (request && request.id !== proposedChange.id) {
    const cancel = <Cancel phone={phone} onClick={onClose} />;
    return (
      <RequestReview
        navigation={scope.navigation}
        isDecisionAllowed={() => sample.canConfirm}
        request={request}
        phone={phone}
        decide={(...args) => {
          void onRequest(...args);
        }}
        dialogCancel={cancel}
        render={({ title, evidence, actions, editing }) => (
          <DecisionShell
            title={title}
            context={
              <AgentMark
                name={request.asker}
                harness={agent(request.asker)?.harness}
                nested
              />
            }
            phone={phone}
            onClose={onClose}
            actionHint={actions && !editing ? chatHint : undefined}
            actions={actions || cancel}
          >
            {evidence}
          </DecisionShell>
        )}
      />
    );
  }
  const check = sample.checks[1];
  if (!check) return null;
  const change = {
    version: revised ? 4 : 3,
    currentDue: sample.due.date,
    due: revised ? "2026-12-15" : "2026-12-12",
    checkId: check.id,
    checkTitle: "Launch assets check",
    currentWording: check.title,
    wording: `${check.title} against the ${revised ? "revised" : "new"} launch checklist`,
  };
  const proposer = agent(proposedChange.asker);
  const sponsor = world.people.find(({ name }) => name === proposer?.sponsor);
  if (!proposer || !sponsor) return null;
  const proposedBy = {
    agent: {
      id: proposer.id,
      name: proposer.name,
      vendor: { name: proposer.vendor, strength: "declared" as const },
    },
    for: { id: sponsor.id, name: sponsor.name },
    at: "2026-11-25T10:42:00Z",
  };
  const rationale =
    "The corrected plan sheet is ready, but the final launch assets need another review.";
  const effect = `1 check starts over. ${proposer.name}’s claimed pass clears.`;
  function binding(due: string, wording: string) {
    const review: Extract<DecisionReview, { kind: "goal" }> = {
      kind: "goal",
      change: {
        id: proposedChange.id,
        title: proposedChange.question,
        version: change.version,
        proposed_by: proposedBy,
        rationale,
        fields: [
          {
            field: "Deadline",
            before: change.currentDue,
            after: due,
            tag: null,
          },
          {
            field: change.checkId,
            before: change.currentWording,
            after: wording,
            tag: null,
          },
        ],
        effects: [effect],
        preview: {
          health: "off_track",
          reason: "Check wording changed.",
          checks: [{ key: change.checkId, state: "not_checked" }],
        },
      },
    };
    return review;
  }
  const ordinary = {
    requires_step_up: false,
    channel_limit: "ordinary" as const,
  };
  const authority: BoundRequestAuthority = {
    requestId: proposedChange.id,
    targetId: goalId,
    version: change.version,
    decisions: [
      {
        ...ordinary,
        required_parts: [],
        operation: "approve_goal",
        label: "Approve change",
        bound: { goal: goalId, version: change.version },
      },
      {
        ...ordinary,
        required_parts: [],
        operation: "decline_goal",
        label: "Decline change",
        bound: { goal: goalId },
      },
    ],
  };
  return (
    <ChangeCardView
      {...scope}
      goalKey={sample.key}
      goalId={goalId}
      requestId={proposedChange.id}
      changeScope={{
        spaceId: scope.spaceId,
        goalKey: sample.key,
        requestId: proposedChange.id,
        proposalId: proposedChange.id,
      }}
      authority={authority}
      review={binding(change.due, change.wording)}
      onPreview={(version, edits) =>
        version === change.version
          ? {
              basedOnVersion: version,
              edits,
              review: binding(edits.due, edits.wording),
              authority,
            }
          : undefined
      }
      mayDecide={sample.canConfirm}
      goal={sample.title}
      context={
        <>
          <AgentMark {...agentProps} badge="corner" /> for{" "}
          {sample.source?.sponsor ?? sample.owner} · Nov 25
        </>
      }
      proposer={proposer.name}
      currentHealth="off_track"
      change={change}
      rationale={rationale}
      effect={effect}
      stale={
        state === "change-stale"
          ? "Stale. Elena Ortiz saved version 3 first. Harbor was asked to propose the change again."
          : undefined
      }
      revised={
        revised
          ? "Changed since you opened it. Harbor updated the deadline and check. Approving applies to the version shown."
          : undefined
      }
      phone={phone}
      chatHint={chatHint}
      onClose={onClose}
      onApprove={(version, edits) => {
        if (version !== change.version) return;
        onChange({
          ...(edits ?? change),
          checkId: check.id,
          wordingVersion: String(Number(check.wordingVersion ?? "1") + 1),
        });
      }}
      onDecline={(version) => {
        if (version === change.version) onChange();
      }}
    />
  );
}
