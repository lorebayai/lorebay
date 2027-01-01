import type { ReactNode } from "react";
import type { Translate } from "@lorebay/ui/messages";
import { viewStateKey } from "../../../../shell/route-navigation";
import type { AgentMarkProps } from "@lorebay/ui/agent-mark";
import type { OwnAgentApproval } from "../own-agent-approval/model";
import {
  requiresInboxHandoff,
  type InboxDecision,
  type InboxOperation,
} from "../../../../api/requests";
import type { DecisionReview, GoalText } from "../../../../api/decision-review";
import type { GoalConfirmation } from "../../../../api/goal-confirmation";
import type { DecisionDetails, Option, Target } from "../request";
import type { ResultVerdictForm } from "../waiting-on-you/result-verdict";

export type Person = { name: string; initials: string };
export type StepUpAgent = Pick<
  AgentMarkProps,
  "name" | "bareName" | "harness" | "tone"
> & {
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
export type KnowledgeProposalBinding = {
  spaceId: string;
  requestId: string;
  batchKey: string;
  entryId: string;
  proposalId: string;
  hash: string;
};

export type BoundKnowledgeReview = {
  binding: KnowledgeProposalBinding;
  review: Extract<DecisionReview, { kind: "knowledge" }>;
  decisions: readonly InboxDecision[];
};

export type BoundResultAuthority = {
  requestId: string;
  taskId: string;
  version: number;
  decisions: readonly InboxDecision[];
};

export type BoundRequestAuthority = {
  requestId: string;
  targetId: string;
  version: number;
  decisions: readonly InboxDecision[];
};

type ResultOperation = "accept_task" | "return_task" | "decline_task";
type KnowledgeOperation = "approve_knowledge" | "decline_knowledge";

export function hasBoundDecision(
  decisions: readonly InboxDecision[],
  operation: InboxOperation,
  bound: Readonly<Record<string, string | number>>,
  focused: boolean,
) {
  return decisions.some(
    (decision) =>
      decision.operation === operation &&
      Object.entries(bound).every(
        ([key, value]) => decision.bound[key] === value,
      ) &&
      (focused || !requiresInboxHandoff(decision)),
  );
}

export function canDecideResult(
  authority: BoundResultAuthority | undefined,
  requestId: string,
  taskId: string,
  version: number,
  operation: ResultOperation,
  focused: boolean,
) {
  return (
    !!authority &&
    authority.requestId === requestId &&
    authority.taskId === taskId &&
    authority.version === version &&
    hasBoundDecision(
      authority.decisions,
      operation,
      { task: taskId, version },
      focused,
    )
  );
}

export function resultAuthorityKey(authority?: BoundResultAuthority) {
  if (!authority) return;
  const { requestId, taskId, version, decisions } = authority;
  return viewStateKey(
    requestId,
    taskId,
    version,
    ...decisions.map((decision) =>
      viewStateKey(
        decision.operation,
        typeof decision.bound.task === "string"
          ? decision.bound.task
          : undefined,
        typeof decision.bound.version === "number"
          ? decision.bound.version
          : undefined,
        decision.requires_step_up,
        decision.channel_limit,
      ),
    ),
  );
}

export function knowledgeBindingKey(binding: KnowledgeProposalBinding) {
  return viewStateKey(
    binding.spaceId,
    binding.requestId,
    binding.batchKey,
    binding.entryId,
    binding.proposalId,
    binding.hash,
  );
}

export function matchedKnowledgeProposal(subject: BoundKnowledgeReview) {
  const { binding, review } = subject;
  if (
    !binding.requestId ||
    !binding.batchKey ||
    !binding.entryId ||
    !binding.proposalId ||
    !binding.hash
  )
    return;
  const matches = review.proposals.filter(
    ({ id }) => id === binding.proposalId,
  );
  if (matches.length !== 1) return;
  const [proposal] = matches;
  if (
    proposal?.request.id === binding.requestId &&
    proposal.request.key === binding.batchKey &&
    proposal.entry.id === binding.entryId &&
    proposal.change.hash === binding.hash
  )
    return proposal;
}

export function canDecideKnowledge(
  subject: BoundKnowledgeReview,
  operation: KnowledgeOperation,
  focused: boolean,
) {
  const proposal = matchedKnowledgeProposal(subject);
  return (
    !!proposal &&
    proposal.state === "open" &&
    proposal.complete &&
    !proposal.out_of_date &&
    (operation !== "approve_knowledge" || !proposal.rule_change || focused) &&
    Array.isArray(proposal.change.difference) &&
    (proposal.change.entry === null ||
      typeof proposal.change.entry.body === "string") &&
    hasBoundDecision(
      subject.decisions,
      operation,
      { proposal: proposal.id, hash: proposal.change.hash },
      focused,
    )
  );
}

export function knowledgeDecisionKey(subject: BoundKnowledgeReview) {
  const proposal = matchedKnowledgeProposal(subject);
  return viewStateKey(
    knowledgeBindingKey(subject.binding),
    proposal?.state,
    canDecideKnowledge(subject, "approve_knowledge", false),
    canDecideKnowledge(subject, "decline_knowledge", false),
    canDecideKnowledge(subject, "approve_knowledge", true),
    canDecideKnowledge(subject, "decline_knowledge", true),
  );
}

type Subject =
  | ({
      kind: "gate";
      amount: string;
      payee: string;
      period: string;
      gate: string;
      authority?: {
        requestId: string;
        version: number;
        decisions: readonly InboxDecision[];
      };
    } & Decision)
  | ({
      kind: "removal";
      access: readonly string[];
      ends: Facts;
      successor: Person;
      succession: string;
      /** Each row carries the space and item at the start and the new owner at the end. */
      takesOver: Facts;
    } & Decision)
  | ({
      kind: "result";
      result: Extract<DecisionReview, { kind: "result" }>;
      taskId: string;
      boundVersion: number;
      authority?: BoundResultAuthority;
      declineTitle: string;
      changesTitle: string;
    } & Decision)
  | ({
      kind: "rule";
      change: Change;
      knowledge?: BoundKnowledgeReview;
      placement: string;
      similar?: readonly string[];
      effects: readonly string[];
      declineTitle: string;
    } & Decision)
  | ({
      kind: "goal-change";
      termsVersion: number;
      proposalId: string;
      boundVersion: number;
      review: Extract<DecisionReview, { kind: "goal" }>;
      decisions: readonly InboxDecision[];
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
  target: Pick<Target, "title" | "href" | "objectKey"> &
    Partial<Pick<Target, "section" | "spaceId">> & {
      space?: string;
      objectId?: string;
    };
  asker: Actor;
  age?: string;
  openedFrom?: string;
};

export type GoalDecisionBinding = {
  spaceId: string;
  goalId: string;
  requestId: string;
};

export type StepUpRequest = Provenance & {
  goalBinding?: GoalDecisionBinding;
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
  actor?: Person;
  channel?: string;
  time: string;
  dateTime?: string;
  detail?: ReactNode;
  knowledge?: KnowledgeProposalBinding;
};

export type Relay = {
  decisionId: string;
  actor: Person;
  agent: StepUpAgent;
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
  goalBinding?: GoalDecisionBinding;
  channel: string;
} & (
  | {
      action: "confirm" | "declined" | "changes";
      version?: number | string;
      termsVersion?: number;
      knowledge?: KnowledgeProposalBinding;
      proposalId?: string;
      taskId?: string;
      operation?: InboxOperation;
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

export function ruleReviewFor(request: StepUpRequest) {
  if (request.subject.kind !== "rule" || request.target.section !== "knowledge")
    return;
  const knowledge = request.subject.knowledge;
  if (!knowledge) return;
  const { binding } = knowledge;
  if (
    binding.spaceId !== request.target.spaceId ||
    binding.requestId !== request.id ||
    binding.batchKey !== request.requestKey ||
    binding.entryId !== request.target.objectId
  )
    return;
  const proposal = matchedKnowledgeProposal(knowledge);
  if (proposal?.rule_change) return { knowledge, proposal };
}

export function goalChangeFor(request: StepUpRequest) {
  if (
    request.subject.kind !== "goal-change" ||
    request.target.section !== "goals" ||
    !request.target.objectId
  )
    return;
  const { review, proposalId, boundVersion, termsVersion } = request.subject;
  if (
    !proposalId ||
    review.change.id !== proposalId ||
    review.change.version !== boundVersion ||
    !Number.isSafeInteger(termsVersion) ||
    termsVersion <= 0 ||
    !Number.isSafeInteger(boundVersion) ||
    boundVersion <= 0
  )
    return;
  return { review, targetId: request.target.objectId };
}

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

function goalTextKey({ parts }: GoalText, includeName = true) {
  return viewStateKey(
    ...parts.map((part) =>
      "quoted" in part
        ? viewStateKey(
            part.quoted,
            part.by.id,
            includeName ? part.by.name : undefined,
          )
        : viewStateKey(part.inferred),
    ),
  );
}

export function goalChangeKey(
  change: Extract<DecisionReview, { kind: "goal" }>["change"],
) {
  const value = (term: GoalText | string | null) =>
    typeof term === "object" && term !== null ? goalTextKey(term, false) : term;
  const inbox = "difference" in change;
  return viewStateKey(
    change.id,
    change.version,
    inbox ? change.termsVersion : undefined,
    change.title,
    change.rationale,
    change.proposed_by?.agent.id,
    change.proposed_by?.for.id,
    change.proposed_by?.at,
    viewStateKey(
      ...(inbox
        ? change.difference
        : change.fields.map(({ field, before, after, tag }) =>
            viewStateKey(field, value(before), value(after), tag),
          )),
    ),
    viewStateKey(...change.effects),
    change.preview?.health,
    change.preview?.reason,
    viewStateKey(
      ...(change.preview?.checks.map(({ id, key, state }) =>
        viewStateKey(id ?? key, state),
      ) ?? []),
    ),
    inbox ? change.freshSignIn : undefined,
  );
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
        subject.authority?.requestId,
        subject.authority?.version,
        ...(subject.authority?.decisions.map(({ operation }) => operation) ??
          []),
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
        resultAuthorityKey(subject.authority),
      );
    case "rule":
      return subject.knowledge
        ? knowledgeDecisionKey(subject.knowledge)
        : subject.change.version;
    case "goal-change":
      return viewStateKey(
        subject.proposalId,
        subject.boundVersion,
        subject.termsVersion,
        goalChangeKey(subject.review.change),
        ...subject.decisions.map(({ operation }) => operation),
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
    case "gate":
      return subject.authority?.version;
    case "goal":
      return subject.preview.revision;
    case "result":
      return subject.result.task.result.version;
    case "rule":
      return subject.knowledge?.binding.hash ?? subject.change.version;
    case "goal-change":
      return subject.review.change.version;
  }
}

export function stepUpChannel(t: Translate, openedFrom?: string) {
  return openedFrom
    ? t("web.requests.stepUp.channelFrom", { from: openedFrom })
    : t("web.requests.stepUp.channel");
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
          goalTextKey(check.wording),
          check.state,
          check.state_line,
          check.source,
          "corroboration" in check ? check.corroboration : undefined,
          viewStateKey(
            ...check.evidence.map(({ label, url, attached }) =>
              viewStateKey(label, url, attached),
            ),
          ),
        ),
      ),
    ),
    viewStateKey(...preview.effects),
    viewStateKey(...preview.spend),
  );
}
