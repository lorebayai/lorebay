import { viewStateKey } from "../../../../shell/route-navigation";
import type { AgentMarkProps } from "@lorebay/ui/agent-mark";
import type { OwnAgentApproval } from "../own-agent-approval/model";
import type { DecisionReview } from "../../../../api/decision-review";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import type { DecisionDetails, Option, Target } from "../request";
import type { ResultVerdictForm } from "../waiting-on-you/result-verdict";

export type Person = { name: string; initials: string };
export type StepUpAgent = Pick<AgentMarkProps, "name" | "harness" | "tone"> & {
  sponsor: string;
};

type Actor = ({ kind: "person" } & Person) | ({ kind: "agent" } & StepUpAgent);

type Facts = readonly { id: string; label: string; value: string }[];

type Decision = {
  title: string;
  confirm: string;
  consequence: string;
};

type Change = { before: string; after: string; version: string };
type CheckWording = {
  words: string;
  source: "owner" | "inferred";
  state: string;
};

type Subject =
  | ({
      kind: "gate";
      amount: string;
      payee: string;
      period: string;
      gate: string;
    } & Decision)
  | ({
      kind: "removal";
      access: readonly string[];
      ends: Facts;
      successor: Person;
      succession: string;
      takesOver: Facts;
    } & Decision)
  | ({
      kind: "result";
      result: Extract<DecisionReview, { kind: "result" }>;
      taskId: string;
      boundVersion: number;
      declineTitle: string;
      changesTitle: string;
    } & Decision)
  | ({
      kind: "rule";
      change: Change;
      placement: string;
      similar?: readonly string[];
      effects: readonly string[];
      declineTitle: string;
    } & Decision)
  | ({
      kind: "goal-change";
      version: string;
      termsVersion: number;
      checkId: string;
      before: CheckWording;
      after: CheckWording;
      effect: string;
      declineTitle: string;
    } & Decision)
  | ({
      kind: "goal";
      revision: number;
      preview: GoalConfirmation;
    } & Decision)
  | { kind: "own-agent"; approval: OwnAgentApproval };

type Provenance = {
  id: string;
  requestKey?: string;
  namespace: string;
  target: Target & { space?: string; objectId?: string };
  asker: Actor;
  age?: string;
  openedFrom?: string;
};

export type StepUpRequest = Provenance & {
  claim?: string;
  subject: Subject;
};

export type StepUpQuestion = Provenance & {
  version: number;
  title: string;
  options: readonly Option[];
};

export type StepUpReceipt = {
  title: string;
  actor: Person;
  channel: string;
  time: string;
  dateTime?: string;
  detail?: string;
};

export type Relay = {
  decisionId: string;
  actor: Person;
  agent: StepUpAgent;
  tool: string;
  time: string;
  dateTime?: string;
  reply: string;
  reading: string;
};

export type StepUpState =
  | { state: "loading" }
  | { state: "offline"; onRetry: () => void }
  | { state: "not-found" | "no-access" | "not-yours" }
  | {
      state: "withdrawn" | "stale";
      target: StepUpRequest["target"];
      detail: string;
    }
  | { state: "pending"; request: StepUpRequest }
  | { state: "decided"; request: StepUpRequest; receipt: StepUpReceipt }
  | RelayState;

export type RelayState = {
  question: StepUpQuestion;
  relay: Relay;
} & (
  | { state: "relayed" | "taken-back" | "reopened" }
  | { state: "answered"; receipt: StepUpReceipt }
);

export type RelayReversal = { requestId: string; decisionId: string };

export type StepUpForm = ResultVerdictForm;

export type StepUpDecision = {
  requestId: string;
  channel: string;
} & (
  | {
      action: "confirm" | "declined" | "changes";
      version?: number | string;
      termsVersion?: number;
      binding?: StepUpTermBinding;
      passes?: readonly string[];
      reason?: string;
      details?: DecisionDetails;
    }
  | {
      action: "answered";
      version: number;
      answer: { optionId: string } | { text: string };
    }
);

type StepUpTermBinding =
  | Pick<
      Extract<Subject, { kind: "gate" }>,
      "kind" | "amount" | "payee" | "period" | "gate"
    >
  | Pick<
      Extract<Subject, { kind: "removal" }>,
      "kind" | "access" | "ends" | "successor" | "succession" | "takesOver"
    >;

export function stepUpTermBinding(
  subject: Subject,
): StepUpTermBinding | undefined {
  switch (subject.kind) {
    case "gate": {
      const { kind, amount, payee, period, gate } = subject;
      return { kind, amount, payee, period, gate };
    }
    case "removal": {
      const { kind, access, ends, successor, succession, takesOver } = subject;
      return {
        kind,
        access: [...access],
        ends: ends.map((row) => ({ ...row })),
        successor: { ...successor },
        succession,
        takesOver: takesOver.map((row) => ({ ...row })),
      };
    }
  }
}

export function subjectDecisionKey(subject: Subject) {
  const facts = (rows: Facts) =>
    viewStateKey(
      ...rows.map(({ id, label, value }) => viewStateKey(id, label, value)),
    );
  switch (subject.kind) {
    case "goal":
      return goalProofKey(subject);
    case "gate":
      return viewStateKey(
        subject.amount,
        subject.payee,
        subject.period,
        subject.gate,
      );
    case "removal":
      return viewStateKey(
        viewStateKey(...subject.access),
        facts(subject.ends),
        subject.successor.name,
        subject.succession,
        facts(subject.takesOver),
      );
    case "result":
      return viewStateKey(
        subject.taskId,
        subject.boundVersion,
        decisionVersion(subject),
      );
    case "rule":
      return subject.change.version;
    case "goal-change":
      return viewStateKey(
        subject.version,
        subject.termsVersion,
        subject.checkId,
        subject.before.words,
        subject.after.words,
        subject.effect,
      );
    case "own-agent":
      return viewStateKey(
        subject.approval.id,
        subject.approval.kind,
        subject.approval.verb,
        ...subject.approval.facts.map(({ label, value }) =>
          viewStateKey(label, value),
        ),
      );
  }
}

export function decisionVersion(subject: Subject) {
  switch (subject.kind) {
    case "goal":
      return subject.preview.revision;
    case "result":
      return subject.result.task.result.version;
    case "rule":
      return subject.change.version;
    case "goal-change":
      return subject.version;
  }
}

export function stepUpChannel(openedFrom?: string) {
  return openedFrom
    ? `on the step-up page, opened from ${openedFrom}`
    : "on the step-up page";
}

export function claimedChecks(preview: GoalConfirmation) {
  return preview.checks
    .filter(({ state }) => state === "claimed_pass")
    .map(({ key }) => key);
}

export function goalProofKey(subject: Extract<Subject, { kind: "goal" }>) {
  return viewStateKey(subject.revision, goalConfirmationKey(subject.preview));
}

export function matchedClaimPasses(
  preview: GoalConfirmation,
  picked: ReadonlySet<string>,
) {
  const claimed = claimedChecks(preview);
  return claimed.filter((key) => picked.has(key));
}

export function goalConfirmationKey(preview: GoalConfirmation) {
  return viewStateKey(
    preview.revision,
    viewStateKey(
      ...preview.checks.map((check) =>
        viewStateKey(
          check.key,
          check.wording,
          check.state,
          check.state_line,
          check.source,
          "corroboration" in check ? check.corroboration : undefined,
          viewStateKey(
            ...check.evidence.map(({ label, href, attached }) =>
              viewStateKey(label, href, attached),
            ),
          ),
        ),
      ),
    ),
    viewStateKey(...preview.effects),
    viewStateKey(...preview.spend),
  );
}
