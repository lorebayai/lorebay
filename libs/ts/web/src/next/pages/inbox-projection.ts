import { personInitials } from "@lorebay/ui/person-initials";
import { agentName } from "../../agent-name";
import { relayProvenance } from "../../relay-provenance";
import type { Translate } from "@lorebay/ui/messages";
import type { FilterSelections } from "@lorebay/ui/filter-bar";
import { formats } from "@lorebay/ui/format";
import type { DecisionReview } from "../../api/decision-review";

import {
  approvedRemovals,
  requiresInboxHandoff,
  type InboxDecision,
  type InboxRequest,
  type NotMe,
  type RelayedDecisionItem,
} from "../../api/requests";
import type { InboxAgent, InboxUpdate } from "../../api/notifications";
import { routePath, type RouteId } from "../../routes";
import {
  agentJoinName,
  knowledgeProposalName,
} from "../../tables/request-name";
import { hasReview } from "../../tables/review-decision";
import type { NotificationGroup } from "../../slots";
import { refusalText } from "../../shell/action-result";
import { allowedRouteHref, routeIsVisible } from "../../shell/route-navigation";
import type { ActivityKind } from "@lorebay/ui/kind-mark";
import {
  type Activity,
  listUpdateActivity,
  requestActivity,
} from "../../views/catch-up/notifications/inbox/activity";
import type {
  InboxDecisionBinding,
  InboxFilterChoices,
  InboxRequestActions,
} from "../../views/catch-up/notifications/inbox/inbox-model";
import {
  knowledgeBatchOutcome,
  withdrawnBatchDecisions,
} from "../../views/spaces/requests/knowledge-batch-receipt";
import { markedRevision } from "../../views/spaces/requests/waiting-on-you/marked-difference";
import { spaceFileDownloadHref } from "./files-data";
import { movedReasonForRequest } from "./request-move";
import {
  spaceOnlyTarget,
  type Outcome,
  type Receipt,
  type Request,
  type Target,
} from "../../views/spaces/requests/request";
import {
  channelWords,
  goalOutcome,
} from "../../views/spaces/requests/goal-outcome";
import type { InboxDetail, InboxFocus, InboxScope } from "../actions/inbox";
import type {
  InboxFilters,
  InboxItem,
  InboxRequestAddress,
} from "./inbox-data";

const minute = 60_000;

function projectTakenBackDecisions(
  t: Translate,
  decisions: InboxRequest["taken_back_decisions"],
) {
  return decisions?.map(({ id, outcome, voided_by }) => ({
    id,
    words: t("web.catchUp.inbox.earlierDecision", {
      outcome: `\u2068${outcome}\u2069`,
      takenBack: t("web.catchUp.inbox.takenBackBy", {
        name: `\u2068${voided_by.name}\u2069`,
      }),
    }),
  }));
}
const verbs = {
  answer_request: "Answered",
  approve_request: "Approved",
  decline_request: "Declined",
  accept_task: "Accepted",
  return_task: "Changes requested",
  decline_task: "Declined",
  approve_knowledge: "Approved",
  decline_knowledge: "Declined",
  dismiss_knowledge: "Dismissed",
  approve_goal: "Approved",
  confirm_goal: "Confirmed",
  not_yet_goal: "Not yet",
  accept_goal: "Accepted",
  decline_goal: "Declined",
  answer_goal: "Provided",
  ack_goal: "Acknowledged",
  hand_off_request: "Handed off",
  reassign_request: "Reassigned",
  ack_request: "Acknowledged",
  ok_agent: "Approved",
  decline_agent: "Declined",
} as const;

export function operationVerb(operation: string) {
  return Object.hasOwn(verbs, operation)
    ? verbs[operation as keyof typeof verbs]
    : undefined;
}

export function verbForRequest(
  row: Pick<InboxRequest, "kind"> & {
    asker?: { kind: string };
    target?: { kind: string } | null;
  },
  operation: string,
) {
  if (row.kind === "question" && operation === "decline_request")
    return "Dismissed";
  if (
    operation === "decline_goal" &&
    row.kind === "proposal" &&
    row.target?.kind === "goal" &&
    row.asker?.kind === "person"
  )
    return "Dismissed";
  return operationVerb(operation);
}

export function asRequestAddress(row: InboxRequest): InboxRequestAddress {
  return { id: row.id, space: row.space };
}

function bindingOf(
  row: InboxRequest,
  decision: InboxDecision,
): InboxDecisionBinding {
  const { bound, operation, label } = decision;
  const targetId = bound.proposal ?? bound.task ?? bound.goal ?? bound.agent;
  const version = bound.hash ?? bound.version ?? bound.revision;
  return {
    operation,
    targetId:
      typeof targetId === "string" ? targetId : (row.target?.id ?? row.id),
    version:
      typeof version === "string" || typeof version === "number"
        ? version
        : (row.target?.version ?? 1),
    label,
  };
}

function canInline(decision: InboxDecision) {
  return !requiresInboxHandoff(decision);
}

export function exactDecision(
  row: InboxRequest,
  binding: InboxDecisionBinding,
) {
  return row.decisions.find((decision) => {
    const candidate = bindingOf(row, decision);
    return (
      candidate.operation === binding.operation &&
      candidate.targetId === binding.targetId &&
      candidate.version === binding.version &&
      canInline(decision)
    );
  });
}

type KnowledgeProposal = Extract<
  DecisionReview,
  { kind: "knowledge" }
>["proposals"][number];
type KnowledgeEntries = Extract<
  DecisionReview,
  { kind: "knowledge" }
>["entries"];
type SettledProposal = KnowledgeProposal & {
  state: "approved" | "declined" | "dismissed";
  entries?: KnowledgeEntries;
};
export type SettledProposals = Readonly<
  Record<string, Readonly<Record<string, SettledProposal>>>
>;

/** Combines live review links with links saved alongside settled proposals. */
export function mergeKnowledgeEntries(
  live: KnowledgeEntries,
  settled: readonly { entries?: KnowledgeEntries }[],
): KnowledgeEntries {
  const saved = settled.flatMap((item) => (item.entries ? [item.entries] : []));
  if (!saved.length) return live;
  const merged: Record<
    string,
    { readonly href: string; readonly title: string }
  > = {};
  for (const entries of saved) Object.assign(merged, entries);
  if (live) Object.assign(merged, live);
  return merged;
}

export function withSettledProposals(
  detail: Extract<InboxDetail, { kind: "request" }>,
  settled: SettledProposals,
): Extract<InboxDetail, { kind: "request" }>;
export function withSettledProposals(
  detail: InboxDetail | undefined,
  settled: SettledProposals,
): InboxDetail | undefined;
export function withSettledProposals(
  detail: InboxDetail | undefined,
  settled: SettledProposals,
): InboxDetail | undefined {
  if (detail?.kind !== "request") return detail;
  const settledRow = settled[detail.row.id];
  if (!settledRow) return detail;
  const review = detail.review;
  if (review && "retry" in review) return detail;
  const value = review && "value" in review ? review.value : undefined;
  if (value && value.kind !== "knowledge") return detail;
  if (!value && detail.row.state !== "open") return detail;
  const live = value?.proposals ?? [];
  const proposals = live.map((proposal) => {
    if (proposal.state !== "open" || proposal.takenBackBy) return proposal;
    const done = settledRow[proposal.id];
    return done && done.change.hash === proposal.change.hash ? done : proposal;
  });
  for (const done of Object.values(settledRow))
    if (!live.some(({ id }) => id === done.id)) proposals.push(done);
  if (!proposals.length) return detail;
  const entries = mergeKnowledgeEntries(
    value?.entries,
    Object.values(settledRow),
  );
  return {
    ...detail,
    review: {
      value: {
        kind: "knowledge",
        proposals,
        ...(entries ? { entries } : {}),
      },
    },
  };
}

export function decisionActions(
  row: InboxRequest,
  review?: DecisionReview,
): InboxRequestActions {
  const inline: Record<string, InboxDecisionBinding> = {};
  const changes: Record<
    string,
    { approve?: InboxDecisionBinding; decline?: InboxDecisionBinding }
  > = {};
  for (const decision of row.decisions) {
    const verb = verbForRequest(row, decision.operation);
    if (
      !verb ||
      !canInline(decision) ||
      (decision.operation === "decline_goal" &&
        row.kind === "proposal" &&
        row.target?.kind === "goal" &&
        !review) ||
      !hasReview(decision, review, row.words)
    )
      continue;
    const binding = bindingOf(row, decision);
    if (
      decision.operation === "approve_knowledge" ||
      decision.operation === "decline_knowledge" ||
      decision.operation === "dismiss_knowledge"
    ) {
      const proposal = decision.bound.proposal;
      if (typeof proposal !== "string") continue;
      const change = (changes[proposal] ??= {});
      change[
        decision.operation === "approve_knowledge" ? "approve" : "decline"
      ] = binding;
    } else {
      inline[verb] = binding;
    }
  }
  return { inline, changes };
}

function isAgentJoin(row: InboxRequest) {
  return (
    row.resolution?.decision === "ok_agent" ||
    row.resolution?.decision === "decline_agent" ||
    row.decisions.some(
      (d) => d.operation === "ok_agent" || d.operation === "decline_agent",
    )
  );
}

// An entry's own name says little without its folder, so its proposal is named as its page is.
function proposedEntryName(t: Translate, row: InboxRequest, reader?: string) {
  const path = row.kind === "proposal" ? row.target?.path : undefined;
  return path
    ? knowledgeProposalName(t, { ...row, target: { path } }, reader)
    : undefined;
}

function shownTitle(t: Translate, row: InboxRequest, reader?: string) {
  if (row.target) return row.target.title;
  if (isAgentJoin(row)) return agentJoinName(t, row, reader);
  if (row.kind === "proposal") {
    const remaining = waitingProposals(row);
    const single = remaining.length === 1 ? remaining[0] : undefined;
    const singleTarget =
      row.state === "open" &&
      typeof single === "object" &&
      single !== null &&
      "target" in single &&
      typeof single.target === "object" &&
      single.target !== null &&
      "path" in single.target &&
      typeof single.target.path === "string"
        ? { path: single.target.path }
        : null;
    return knowledgeProposalName(
      t,
      { ...row, target: singleTarget, proposals: remaining },
      reader,
    );
  }
  return undefined;
}

export function ifNoAnswerBy(
  at: string | undefined,
  locale: string,
  now: number,
  timeZone = "UTC",
): string | undefined {
  if (!at || !Number.isFinite(Date.parse(at))) return undefined;
  const format = formats(locale, timeZone);
  const time = format.time(at);
  return format.isoDay(at) === format.isoDay(now)
    ? time
    : `${format.date(at, now)}, ${time}`;
}

function removedKnowledgeFromRow(
  row: InboxRequest,
  scoped?: { namespace: string; space: string },
  focus?: Extract<InboxDetail, { kind: "request" }>,
): Request["removedKnowledge"] {
  const removals = approvedRemovals(row);
  if (!removals.length) return;
  const words = row.words;
  return removals.map((proposal) => {
    const item =
      words && "proposals" in words
        ? words.proposals.find((entry) => entry.id === proposal.id)
        : undefined;
    const comparison = item && "removes_rule" in item ? item : undefined;
    const difference = item && "difference" in item ? item.difference : [];
    const body = difference
      .map((line) => markedRevision(line))
      .filter((part) => part.marked)
      .map((part) => part.before)
      .join("\n\n");
    const live = focus?.removedKnowledge?.targets[proposal.id];
    const href =
      scoped && live
        ? routePath("knowledge", {
            ...scoped,
            path: `${live.path}/history`,
          })
        : undefined;
    return {
      id: proposal.id,
      ...(proposal.target.key ? { key: proposal.target.key } : {}),
      title: live?.title ?? (proposal.target.title || proposal.proposed_title),
      ...(href ? { href } : {}),
      ...(comparison?.removes_rule ? { rule: true } : {}),
      ...(body ? { body } : {}),
    };
  });
}

const paymentAction =
  /^\s*(pay|reimburse|wire|send\s+(?:a\s+)?payment|transfer\s+(?:funds|money))\b/iu;
const amountKey = /^amount$/iu;
const currencyAmount = /^[+-]?[$€£¥₹]\s*\d|^[A-Z]{3}\s+\d/u;
const payeeKey = /^payee$/iu;
const periodKey = /^(period|frequency)$/iu;
const purposeKey = /^(for|purpose)$/iu;

export function approvalPayment(
  values: readonly { name: string; value: string }[],
  action?: string,
): {
  amount?: string;
  payee?: string;
  approvalPeriod?: string;
  approvalPurpose?: string;
} {
  if (!action || !paymentAction.test(action)) return {};
  const amount = values.find(
    (entry) =>
      amountKey.test(entry.name.trim()) &&
      currencyAmount.test(entry.value.trim()),
  )?.value;
  const payee = values.find((entry) => payeeKey.test(entry.name.trim()))?.value;
  if (!amount || !payee) return {};
  return {
    amount,
    payee,
    approvalPeriod: values.find((entry) => periodKey.test(entry.name.trim()))
      ?.value,
    approvalPurpose: values.find((entry) => purposeKey.test(entry.name.trim()))
      ?.value,
  };
}

export function projectApprovalFile(
  file:
    | {
        id: string;
        version_id: string;
        version_number: number;
        name: string;
        size_bytes?: number;
        file_kind?: string;
      }
    | undefined,
  download?: {
    webBase: string;
    namespaceId: string;
    spaceId: string;
    spaceSlug: string;
  },
) {
  if (!file) return undefined;
  return {
    id: file.id,
    versionId: file.version_id,
    versionNumber: file.version_number,
    name: file.name,
    sizeBytes: file.size_bytes,
    fileKind: file.file_kind,
    downloadHref: download
      ? spaceFileDownloadHref(
          download.webBase,
          {
            namespace: download.namespaceId,
            spaceId: download.spaceId,
            spaceSlug: download.spaceSlug,
          },
          file.id,
          file.version_number,
        )
      : undefined,
  };
}

export function requestView(
  t: Translate,
  locale: string,
  row: InboxRequest,
  scope: InboxScope,
  now: number,
  focus?: Extract<InboxDetail, { kind: "request" }>,
  reader?: string,
  timeZone?: string,
  webBase?: string,
): Request {
  const words = (row.words ?? {}) as NonNullable<InboxRequest["words"]>;
  const kind = (
    {
      answer: "Question",
      approve: "Approval",
      review: "Review",
      decide: "Goal decision",
    } as const
  )[row.verb];
  const asked =
    "question" in words
      ? words.question
      : "action" in words
        ? words.action
        : "headline" in words
          ? words.headline
          : "ask" in words
            ? words.ask
            : "needs" in words
              ? words.needs
              : undefined;
  const minutes = (now - Date.parse(row.asked_at)) / minute;
  const focusTarget = focus?.target;
  const space = row.space;
  const scoped = space && { namespace: scope.namespace, space: space.slug };
  const history =
    focusTarget?.kind === "knowledge" &&
    "history" in focusTarget &&
    focusTarget.history;
  const href =
    scoped && focusTarget
      ? focusTarget.kind === "knowledge"
        ? routePath("knowledge", {
            ...scoped,
            path: history
              ? `${focusTarget.path}/history`
              : row.kind === "approval" && row.target?.kind === "entry"
                ? row.target.id
                : focusTarget.path,
          })
        : routePath(focusTarget.kind, { ...scoped, key: focusTarget.key })
      : undefined;
  const section =
    row.target?.kind === "goal"
      ? "goals"
      : row.target?.kind === "entry"
        ? "knowledge"
        : "tasks";
  const review =
    focus?.review && "value" in focus.review ? focus.review.value : undefined;
  const goalChange = review?.kind === "goal";
  // Only a reader who may decide here is held to a step-up; "Not yet…" never is.
  const requiresStepUp =
    focus?.canDecide &&
    row.decisions.some(
      (decision) =>
        decision.operation !== "not_yet_goal" &&
        (focus.handoff
          ? true
          : !(
              row.kind === "proposal" &&
              section === "goals" &&
              decision.operation === "approve_goal"
            )) &&
        requiresInboxHandoff(decision),
    );
  const askingPerson = row.asker.kind === "person";
  const askerLabel =
    reader && row.asker.kind === "agent" && row.asker.name
      ? agentName(t, row.asker.name, row.asker.sponsor, reader)
      : undefined;
  const approvalEntryTitle =
    row.kind === "approval" && row.target?.kind === "entry" && row.target.path
      ? row.target.path
      : undefined;
  const target: Target =
    !row.target && row.kind !== "proposal" && !isAgentJoin(row)
      ? spaceOnlyTarget(
          t,
          space?.id ?? "",
          askerLabel ?? row.asker.name ?? "",
          kind,
        )
      : {
          spaceId: space?.id ?? "",
          section,
          title: approvalEntryTitle ?? shownTitle(t, row, reader) ?? "",
          href,
          objectKey: row.target?.key ?? undefined,
          ...(history ? { history: true } : {}),
        };
  return {
    id: row.id,
    kind,
    asker: row.asker.name ?? "",
    askerLabel,
    askerSponsor:
      row.asker.kind === "agent" ? row.asker.sponsor.name : undefined,
    askerId: row.asker.kind === "agent" ? row.asker.id : undefined,
    askerHarness:
      row.asker.kind === "agent" ? row.asker.vendor?.name : undefined,
    assignedTo: row.waits_on?.name ?? "",
    age: formats(locale).age(minutes),
    minutes,
    question:
      asked ??
      proposedEntryName(t, row, reader) ??
      shownTitle(t, row, reader) ??
      "",
    composed: asked === undefined || undefined,
    target,
    targetRequestId: row.key ?? undefined,
    blocking: row.blocking,
    taskFinished: row.task?.state === "done" || undefined,
    takenBackDecisions: projectTakenBackDecisions(t, row.taken_back_decisions),
    meanwhile: words.meanwhile,
    options: "options" in words ? words.options : undefined,
    optionOnly:
      ("take_option_id" in words && Boolean(words.take_option_id)) || undefined,
    why: "why" in words ? words.why : undefined,
    ifNoAnswer: "if_no_answer" in words ? words.if_no_answer?.text : undefined,
    ifNoAnswerBy: ifNoAnswerBy(
      "if_no_answer" in words ? words.if_no_answer?.by : undefined,
      locale,
      now,
      timeZone,
    ),
    approval:
      "action" in words
        ? {
            values: words.values,
            gate: words.gate,
            gateWording: words.gate_wording,
            file: projectApprovalFile(
              words.file,
              space && webBase !== undefined
                ? {
                    webBase,
                    namespaceId: scope.namespaceId,
                    spaceId: space.id,
                    spaceSlug: space.slug,
                  }
                : undefined,
            ),
            preview: words.preview?.filter(
              (item): item is string => typeof item === "string",
            ),
          }
        : undefined,
    ...("action" in words ? approvalPayment(words.values, words.action) : {}),
    serverWorded:
      "action" in words ? Boolean(words.server_worded) || undefined : undefined,
    serverActed:
      "action" in words ? Boolean(words.server_acted) || undefined : undefined,
    agentJoin: isAgentJoin(row) || undefined,
    submittedVersion:
      "headline" in words
        ? words.version
        : row.kind === "result"
          ? row.resolution?.version
          : undefined,
    answerVersion: (() => {
      const decision = row.decisions.find(
        (item) => item.operation === "answer_request",
      );
      const raw = decision?.bound.version;
      return typeof raw === "number" && Number.isInteger(raw) && raw > 0
        ? raw
        : undefined;
    })(),
    hold:
      row.state === "open" &&
      row.hold?.kind === "pick" &&
      row.hold.state === "held"
        ? {
            id: row.hold.id,
            state: "held" as const,
            optionId: row.hold.option.id,
            optionLabel: row.hold.option.label,
          }
        : undefined,
    result: "headline" in words ? { name: words.headline } : undefined,
    review,
    reviewError:
      focus?.review && "detail" in focus.review
        ? refusalText(t, focus.review)
        : undefined,
    removedKnowledge: removedKnowledgeFromRow(row, scoped ?? undefined, focus),
    ...(focus?.removedKnowledge?.entries
      ? { knowledgeEntries: focus.removedKnowledge.entries }
      : {}),
    goalAction: goalChange
      ? row.asker.kind === "person"
        ? "dismiss"
        : "change"
      : "proposals" in words && section === "goals"
        ? "proposal"
        : "ask" in words
          ? "ownership"
          : "needs" in words
            ? "provide"
            : "checks" in words
              ? "confirm"
              : undefined,
    achievementChecks: "checks" in words ? words.checks : undefined,
    heldSpaceDetail: row.held_space_detail ?? undefined,
    movedReason: movedReasonForRequest(
      t,
      row.state === "open",
      row.hand_offs,
      reader,
    ),
    alreadyHolds: row.already_holds ?? undefined,
    requiresStepUp,
    stepUpScope: requiresStepUp ? { spaceId: row.space?.id } : undefined,
    stepUpHref: requiresStepUp ? focus.handoff : undefined,
    note: row.fold
      ? t("web.catchUp.inbox.foldCount", { count: row.fold.count })
      : row.agent_open_count
        ? t("web.catchUp.inbox.agentOpenCount", { count: row.agent_open_count })
        : undefined,
    person: askingPerson,
    due: row.due ? (Date.parse(row.due) - now) / minute : undefined,
  };
}

export function resolutionOutcome(
  t: Translate,
  row: InboxRequest,
  reader: string | undefined,
): Outcome | undefined {
  if (row.state === "stale")
    return {
      verb: "Out of date",
      answer: row.reason ?? t("web.catchUp.inbox.requestClosed"),
      channel: "",
    };
  if (row.state === "withdrawn") {
    const answer =
      row.reason ??
      row.cause?.replaceAll("_", " ") ??
      t("web.catchUp.inbox.askerWithdrew");
    return {
      verb: "Withdrawn",
      answer,
      channel: "",
      knowledgeDecisions: withdrawnBatchDecisions(t, row),
    };
  }
  const resolution = row.resolution;
  if (!resolution) return;
  const { decision, by, outcome } = resolution;
  if (decision === "confirm_goal" || decision === "not_yet_goal")
    return goalOutcome(t, decision, {
      ...resolution,
      you: Boolean(reader) && by?.id === reader,
      name: by?.name,
      reason: outcome,
      showChannelSeparately: Boolean(resolution.relay?.attribution),
    });
  const batch = knowledgeBatchOutcome(t, row, resolution);
  if (batch)
    return {
      verb: "Resolved",
      actor: by?.name,
      answer: batch.summary,
      message: batch.summary,
      channel: channelWords(t, resolution),
      knowledgeDecisions: batch.decisions,
      closingKnowledgeDecision: batch.closing,
    };
  const verb = resolution.drops_goal
    ? "Dropped"
    : (verbForRequest(row, resolution.decision) ?? "Resolved");
  const answer = resolution.outcome_bare
    ? ""
    : (resolution.result_decline_detail ?? outcome);
  return {
    verb,
    actor: resolution.by?.name,
    answer,
    channel: channelWords(t, resolution),
    message: resolution.by ? undefined : resolution.outcome,
  };
}

export function questionReceiptTrail(
  locale: string,
  row: InboxRequest,
  readAt: number,
  scope: InboxScope,
  base: string,
  timeZone: string,
  focus?: Extract<InboxDetail, { kind: "request" }>,
): Receipt["trail"] {
  if (
    row.verb !== "answer" ||
    !row.resolution ||
    row.resolution.decision === "decline_request"
  )
    return;
  const clock = (at: string) =>
    activityTime(locale, readAt, (readAt - Date.parse(at)) / minute, timeZone)
      .clock;
  const answered = clock(row.resolution.resolved_at);
  if (row.asker.kind !== "agent") return { answered };
  const { picked_up_at, addressed } = row.receipts;
  const target = focus?.target;
  const href =
    addressed &&
    row.space &&
    target?.kind === "task" &&
    (!row.task || row.task.task_id === row.target?.id) &&
    focus?.navigation
      ? allowedRouteHref(
          base,
          focus.navigation,
          `${routePath("task", { namespace: scope.namespace, space: row.space.slug, key: target.key })}#decision-${encodeURIComponent(addressed.key)}`,
          "task",
          { spaceId: row.space.id },
        )
      : undefined;
  return {
    answered,
    pickedUp: picked_up_at ? clock(picked_up_at) : undefined,
    addressed: addressed?.key,
    href,
  };
}

export function reversalBinding(target: NotMe): InboxDecisionBinding {
  if (target.operation === "not_me_request")
    return {
      operation: target.operation,
      targetId: target.request.id,
      version: target.decision,
    };
  if (target.operation === "not_me_task")
    return {
      operation: target.operation,
      targetId: target.task.task_id,
      version: target.decision,
    };
  return {
    operation: target.operation,
    targetId: target.entry.id,
    version: target.version ?? target.mark,
  };
}

function receiptReversal(target: NotMe | null | undefined) {
  return {
    takeBack:
      target?.state === "available" ? reversalBinding(target) : undefined,
    undoTakeBack:
      target?.state === "held" ? reversalBinding(target) : undefined,
  };
}

export function waitingProposals<
  T extends Pick<InboxRequest, "state" | "proposals">,
>(row: T): T["proposals"] {
  if (row.state !== "open") return row.proposals;
  const hasFields = row.proposals.some(
    (item) =>
      typeof item === "object" &&
      item !== null &&
      ("status" in item || "outdated" in item),
  );
  if (!hasFields) return row.proposals;
  return row.proposals.filter((item) => {
    if (typeof item !== "object" || item === null) return false;
    if ("status" in item && item.status !== "pending") return false;
    if ("outdated" in item && item.outdated === true) return false;
    return true;
  });
}

export function requestRowActivity(
  row: InboxRequest,
  request: Request,
  now: number,
  canReverse: boolean,
  outcome: Outcome | undefined,
  t: Translate,
  reader?: string,
): Activity {
  const item = requestActivity(request, outcome);
  item.object = proposedEntryName(t, row, reader) ?? item.object;
  const asker =
    row.asker.kind === "agent" && row.asker.name
      ? agentName(t, row.asker.name, row.asker.sponsor, reader)
      : request.asker;
  item.spaceName = row.space?.name;
  if (row.state === "withdrawn" || row.state === "stale") {
    const at = row.decided_at ?? row.asked_at;
    const text = outcome?.answer || outcome?.message || "";
    return {
      ...item,
      waiting: undefined,
      actor: undefined,
      actorIsYou: undefined,
      noteKind: undefined,
      note: text,
      minutes: (now - Date.parse(at)) / minute,
      receipt: {
        verb: row.state === "stale" ? "Out of date" : "Withdrawn",
        text,
        channel: "",
      },
    };
  }
  if (!row.resolution || !item.receipt) {
    if (!outcome && row.asker.kind === "agent" && row.asker.name) {
      item.actor = asker;
      item.actorType = "agent";
      item.actorInitial = personInitials(row.asker.name, 1);
    }
    return item;
  }
  const target = row.resolution.not_me;
  const batch = Boolean(outcome?.knowledgeDecisions);
  const attribution = batch
    ? undefined
    : (row.resolution.relay?.attribution ?? undefined);
  const goalProvenance =
    row.kind === "achievement" &&
    attribution &&
    relayProvenance(item.receipt.channel, attribution);
  const taken =
    target?.state === "voided" &&
    !row.resolution.outcome_names_take_back &&
    !outcome?.closingKnowledgeDecision
      ? t("web.catchUp.inbox.takenBackBy", {
          name: `\u2068${target.voided_by.name}\u2069`,
        })
      : undefined;
  return {
    ...item,
    actor: row.resolution.by?.name,
    actorIsYou: undefined,
    takenBack:
      target?.state === "voided" ||
      row.resolution.outcome_names_take_back ||
      undefined,
    noteKind: undefined,
    note: goalProvenance ? "" : (attribution ?? row.resolution.by?.name ?? ""),
    state: goalProvenance ? [item.state, " · ", goalProvenance] : item.state,
    after: taken,
    minutes: (now - Date.parse(row.resolution.resolved_at)) / minute,
    receipt: {
      ...item.receipt,
      channel: batch ? "" : item.receipt.channel,
      channelCode: batch ? undefined : item.receipt.channelCode,
      reply: batch ? undefined : (row.resolution.relay?.quote ?? undefined),
      replyBy: batch
        ? undefined
        : (row.resolution.relay?.sponsor.name ?? row.resolution.by?.name),
      attribution,
      ...(canReverse && !batch ? receiptReversal(target) : {}),
    },
  };
}

export function canReverseUpdate({
  update,
  navigation,
}: Extract<InboxDetail, { kind: "update" }>) {
  return (
    !!navigation &&
    routeIsVisible(navigation, "inbox") &&
    !update.account &&
    (update.space !== null || update.not_me?.operation === "not_me_request")
  );
}

export function updateRowActivity(
  update: InboxUpdate,
  now: number,
  t: Translate,
  reader?: string,
): Activity {
  const item = listUpdateActivity(update, now);
  if (!update.agent) return item;
  const { name, sponsor } = update.agent;
  const actor = agentName(t, name, sponsor, reader);
  return { ...item, actor, by: actor, actorInitial: personInitials(name, 1) };
}

export function updateActivity(
  update: InboxUpdate,
  now: number,
  base: string,
  detail: Extract<InboxDetail, { kind: "update" }> | undefined,
  t: Translate,
  reader?: string,
): Activity {
  const show = detail?.update;
  const nav = detail?.navigation;
  const scope = { spaceId: update.space?.id };
  const link = (
    href: string | null | undefined,
    routes?: readonly RouteId[],
  ) =>
    nav
      ? allowedRouteHref(base, nav, href ?? undefined, routes, scope)
      : undefined;
  const target = show?.not_me ?? update.not_me;
  const receipt = target && {
    verb: target.state === "voided" ? "Taken back" : "",
    text: "",
    channel: "",
    // A whole sentence, so the notice's actor isn't read as who was taken back.
    closingDecision:
      target.state === "voided"
        ? t("web.catchUp.inbox.takenBackBy", {
            name: `\u2068${target.voided_by.name}\u2069`,
          })
        : undefined,
    ...(detail && canReverseUpdate(detail) ? receiptReversal(target) : {}),
  };
  const action = show?.action;
  const href = action && link(action.url);
  const baseActivity = updateRowActivity(update, now, t, reader);
  const splitShow =
    !baseActivity.title &&
    (baseActivity.kind === "Space" || baseActivity.kind === "Org") &&
    show?.text
      ? show.text.indexOf("\n")
      : -1;
  return {
    ...baseActivity,
    text:
      splitShow !== -1 && show?.text
        ? show.text.slice(0, splitShow)
        : (show?.text ?? baseActivity.text),
    note:
      splitShow !== -1 && show?.text
        ? show.text.slice(splitShow + 1).replaceAll("\n", " · ")
        : baseActivity.note,
    approvedText:
      target?.state === "available" ? detail?.approvedText : undefined,
    approvedGoal:
      target?.state === "available" ? detail?.approvedGoal : undefined,
    href:
      link(detail?.destination, ["task", "file", "knowledge", "request"]) ??
      link(show?.short_link, [
        "request_link",
        "goal_link",
        "task_link",
        "knowledge_link",
        "file_link",
        "space_link",
        "step_up_link",
      ]),
    receipt: receipt ?? undefined,
    records: show?.records.map((record) => ({
      ...record,
      href: link(record.short_link),
    })),
    action: action && href ? { label: action.label, href } : undefined,
  };
}

export function activityTime(
  locale: string,
  anchor: number,
  minutes: number,
  timeZone: string,
) {
  const date = new Date(anchor - minutes * minute);
  const fmt = formats(locale, timeZone);
  const day = fmt.dateTime(date, { month: "long", day: "numeric" });
  const clock = fmt.time(date);
  return {
    day,
    label: `${day} · ${clock}`,
    clock,
    dateTime: date.toISOString(),
  };
}

export function filterSelections(value: InboxFilters): FilterSelections {
  return {
    ...(value.space ? { space: [value.space] } : {}),
    ...(value.kind ? { kind: [value.kind] } : {}),
    ...(value.agent ? { agent: [value.agent] } : {}),
    ...(value.unread ? { unread: ["yes"] } : {}),
  };
}

const updateChoices = [
  ["requests", "web.catchUp.inbox.choiceRequests"],
  ["results_and_tasks", "web.catchUp.inbox.choiceResultsAndTasks"],
  ["goals", "web.catchUp.inbox.choiceGoals"],
  ["people_and_spaces", "web.catchUp.inbox.choicePeopleAndSpaces"],
  ["security", "web.catchUp.inbox.choiceSecurity"],
] as const;
const requestChoices = [
  ["question", "web.catchUp.inbox.choiceQuestions"],
  ["approval", "web.catchUp.inbox.choiceApprovals"],
  ["result", "web.catchUp.inbox.choiceResults"],
  ["proposal", "web.catchUp.inbox.choiceProposals"],
  ["achievement", "web.catchUp.inbox.choiceAchievements"],
  ["ownership", "web.catchUp.inbox.choiceOwnership"],
  ["blocked", "web.catchUp.inbox.choiceBlocked"],
] as const;

export function inboxFilterChoices(
  t: Translate,
  tab: InboxFilters["tab"],
  spaces: readonly { id: string; name: string }[],
  agents: ReadonlyMap<string, InboxAgent>,
  group: NotificationGroup | null = null,
  reader?: string,
): InboxFilterChoices[] {
  const groupLabel = group?.label.trim() ? group.label : undefined;
  return [
    {
      id: "space",
      label: t("web.catchUp.inbox.filterSpace"),
      options: spaces.map(({ id, name }) => ({ value: id, label: name })),
    },
    {
      id: "kind",
      label: t("web.catchUp.inbox.filterKind"),
      options: (tab === "all" ? updateChoices : requestChoices).map(
        ([value, labelKey]) => ({
          value,
          label:
            tab === "all" && value === group?.choice && groupLabel
              ? groupLabel
              : t(labelKey),
        }),
      ),
    },
    {
      id: "agent",
      label: t("web.catchUp.inbox.filterAgent"),
      options: [...agents].map(([value, agent]) => ({
        value,
        label: agentName(t, agent.name, agent.sponsor, reader),
      })),
    },
    ...(tab === "all"
      ? [
          {
            id: "unread",
            label: t("web.catchUp.inbox.filterReadStatus"),
            options: [
              { value: "yes", label: t("web.catchUp.inbox.filterUnreadOnly") },
            ],
          },
        ]
      : []),
  ];
}

export function canReverseRelayed({
  navigation,
}: Extract<InboxDetail, { kind: "relayed" }>) {
  return !!navigation && routeIsVisible(navigation, "inbox");
}

function relayedKind(item: RelayedDecisionItem): ActivityKind {
  switch (item.request_kind) {
    case "question":
      return "Question";
    case "approval":
      return "Approval";
    case "result":
      return "Result";
    case "proposal":
      return item.target?.kind === "goal" ? "Goal decision" : "Knowledge";
    case "achievement":
    case "blocked":
    case "blocked_goal":
      return "Goal decision";
    case "ownership":
      return "Goal decision";
  }
  switch (item.operation) {
    case "up_to_date_knowledge":
      return "Knowledge";
    case "accept_task":
    case "return_task":
    case "decline_task":
      return "Result";
    case "answer_goal":
      return "Goal decision";
  }
  switch (item.target?.kind) {
    case "entry":
      return "Knowledge";
    case "goal":
      return "Goal";
    case "task":
      return "Task";
    default:
      return "Question";
  }
}

export function relayedDecisionActivity(
  item: RelayedDecisionItem,
  now: number,
  base: string,
  detail: Extract<InboxDetail, { kind: "relayed" }> | undefined,
  t: Translate,
  reader?: string,
  canReverseList = false,
): Activity {
  const nav = detail?.navigation;
  const scope = { spaceId: item.space.id };
  const link = (
    href: string | null | undefined,
    routes?: readonly RouteId[],
  ) =>
    nav
      ? allowedRouteHref(base, nav, href ?? undefined, routes, scope)
      : undefined;
  const current = detail?.item ?? item;
  const target = current.not_me;
  const quote = (current.relay.quote ?? "").trim();
  const outcome = current.outcome.trim();
  const words = quote || outcome;
  const distinctOutcome =
    quote && outcome && quote !== outcome ? outcome : undefined;
  const channel = channelWords(t, current);
  const attribution = current.relay.attribution ?? undefined;
  const relayAgent = agentName(
    t,
    current.relay.agent.name,
    current.relay.sponsor,
    reader,
  );
  const allowReverse = detail ? canReverseRelayed(detail) : canReverseList;
  const receipt = {
    verb: target?.state === "voided" ? "Taken back" : (distinctOutcome ?? ""),
    text: "",
    closingDecision:
      target?.state === "voided"
        ? t("web.catchUp.inbox.takenBackBy", {
            name: `\u2068${target.voided_by.name}\u2069`,
          })
        : (distinctOutcome ?? ""),
    channel,
    channelCode: current.channel_code ?? undefined,
    attribution,
    ...(allowReverse ? receiptReversal(target) : {}),
  };
  return {
    id: current.id,
    actor: relayAgent,
    actorType: "agent",
    actorInitial: personInitials(current.relay.agent.name, 1),
    by: relayAgent,
    text: words,
    title: words,
    object: current.target?.title ?? current.request?.key ?? undefined,
    note: relayProvenance(channel, attribution) ?? relayAgent,
    kind: relayedKind(current),
    group: "Requests",
    space: current.space.id,
    spaceName: current.space.name,
    minutes: (now - Date.parse(current.decided_at)) / minute,
    approvedText:
      target?.state === "available" ? detail?.approvedText : undefined,
    href:
      link(detail?.destination, [
        "task",
        "file",
        "knowledge",
        "request",
        "goal",
      ]) ??
      link(current.request?.short_link ?? current.target?.short_link, [
        "request_link",
        "goal_link",
        "task_link",
        "knowledge_link",
        "file_link",
        "space_link",
        "step_up_link",
      ]),
    state:
      target?.state === "voided"
        ? t("web.catchUp.inbox.takenBack")
        : (distinctOutcome ?? ""),
    receipt,
  };
}

export function readFocus(item: InboxItem): InboxFocus {
  if ("row" in item) return { request: asRequestAddress(item.row) };
  if ("update" in item) return { update: item.update.id };
  return {
    relayed: {
      id: item.relayed.id,
      space: { id: item.relayed.space.id, slug: item.relayed.space.slug },
      agentId: item.relayed.relay.agent.id,
    },
  };
}
