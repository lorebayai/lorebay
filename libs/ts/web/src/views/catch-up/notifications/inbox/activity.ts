import type { ReactNode } from "react";
import type { ActivityKind, KindActor } from "@lorebay/ui/kind-mark";
import type { DecisionReview } from "../../../../api/decision-review";
import type { InboxUpdate } from "../../../../api/notifications";
import {
  shownTarget,
  type Request,
  type Outcome,
  type ResultEvidence,
} from "../../../spaces/requests/request";

type UpdateKind =
  "Requests" | "Results and tasks" | "Goals" | "People and spaces" | "Security";

export type ActivityTime = {
  day: string;
  label: string;
  clock: string;
  dateTime: string;
};
export type ReadActivityTime = (minutes: number) => ActivityTime;

import type { InboxDecisionBinding } from "./inbox-model";

export type Activity = {
  id: string;
  actor?: string;
  actorType?: KindActor["type"];
  actorInitial?: string;
  /** True when the update belongs to the viewer's account rather than an org. */
  account?: boolean;
  /** True when the viewer themselves performed this action. */
  actorIsYou?: boolean;
  /** True when a resolved decision was taken back (structured voided state). */
  takenBack?: boolean;
  /** True when an open request is still waiting on the viewer. */
  waiting?: boolean;
  /** True when the update reports removal from a space. */
  removedFromSpace?: boolean;
  /** Canonical resolution verb code when resolved. */
  outcomeVerb?: string;
  /** Structured outcome state for catalog rendering when no rich/message override exists. */
  outcomeState?: { verb: string; answer: string };
  /** Identifies whether `note` came from `requestActivity` and may be reworded via catalog. */
  noteKind?: "request" | "resolved";
  by?: string;
  verb?: string;
  object?: string;
  /** The unmodified server sentence when structured parts are absent. */
  text?: string;
  /** Words after the object, when the sentence needs them. */
  after?: string;
  /** The second line of a two-line row: who did what. */
  note: string;
  title?: string;
  taskActivity?: string;
  /** One fact about the object, shown in the pane. */
  fact?: string;
  approvedText?: { summary?: string | null; content?: string | null };
  approvedGoal?:
    | Extract<DecisionReview, { kind: "goal-terms" }>
    | { kind: "goal-changes"; lines: string[] };
  result?: ResultEvidence;
  kind?: ActivityKind;
  group?: UpdateKind;
  space?: string;
  spaceName?: string;
  /** Whether `text` already names `space`. */
  spaceInText?: boolean;
  minutes: number;
  href?: string;
  /** Present only on an Inbox update that can be marked. */
  updateId?: string;
  unread?: boolean;
  request?: Request;
  state?: ReactNode;
  receiptKey?: string;
  receipt?: {
    verb: string;
    text: string;
    channel: string;
    channelCode?: string;
    closingDecision?: string;
    reply?: string;
    replyBy?: string;
    attribution?: string;
    takeBack?: InboxDecisionBinding;
    undoTakeBack?: InboxDecisionBinding;
    effect?: string;
  };
  records?: readonly {
    key: string;
    title?: string;
    state?: string;
    href?: string;
  }[];
  action?: { label: string; href: string };
  earlier?: boolean;
};

export function isOpenRequest(item: Activity) {
  return !!item.request && !item.receipt;
}

export function requestActivity(
  request: Request,
  outcome?: Outcome,
  held = false,
): Activity {
  const { kind, target, asker } = request;
  const actor = outcome ? (outcome.actor ?? "You") : (request.who ?? asker);
  const verb = outcome
    ? outcome.verb.toLowerCase()
    : kind === "Question"
      ? "asks"
      : kind === "Approval"
        ? "asks you to approve"
        : kind === "Goal decision"
          ? "asks you to decide"
          : "asks you to review";
  const words = request.composed ? request.question : `“${request.question}”`;
  return {
    id: request.id,
    actor,
    actorIsYou: outcome ? !outcome.actor : undefined,
    waiting: !outcome || undefined,
    outcomeVerb: outcome?.verb,
    outcomeState:
      outcome && !outcome.rich && !outcome.message
        ? { verb: outcome.verb, answer: outcome.answer }
        : undefined,
    noteKind: outcome ? "resolved" : "request",
    by: asker,
    verb,
    note: `${actor} ${verb}`,
    object: request.fold
      ? request.question
      : kind === "Question"
        ? outcome
          ? (shownTarget(target)?.title ?? words)
          : words
        : request.amount
          ? [request.amount, request.payee && `to ${request.payee}`]
              .filter(Boolean)
              .join(" ")
          : request.changes
            ? `${String(request.changes.length)} changes to ${target.title}`
            : // An Approval's words say what is done; its target only says to what.
              (request.result?.name ??
              (kind === "Approval" ? undefined : shownTarget(target)?.title) ??
              words),
    kind: kind,
    group: "Requests",
    space: target.spaceId,
    minutes: request.minutes,
    href: target.href,
    request,
    state: !outcome
      ? "Waiting on you"
      : (outcome.rich ??
        outcome.message ??
        [outcome.verb, outcome.answer].filter(Boolean).join(" · ")),
    receipt:
      outcome && !held
        ? {
            verb: outcome.verb,
            text: outcome.answer,
            channel: outcome.channel ?? "On the web",
            channelCode: outcome.channel === undefined ? "web" : undefined,
            closingDecision: outcome.closingKnowledgeDecision,
          }
        : undefined,
  };
}

const minute = 60_000;
const updateKinds = {
  result: ["Result", "Results and tasks"],
  task: ["Task", "Results and tasks"],
  knowledge: ["Knowledge", "Results and tasks"],
  goal: ["Goal", "Goals"],
  space: ["Space", "People and spaces"],
  org: ["Org", "People and spaces"],
  comment: ["Comment", "People and spaces"],
  security: ["Security", "Security"],
} as const;
// Only Core renderers that embed the space name unconditionally omit the row's space suffix.
const spaceNamedKinds = new Set([
  "space",
  "task",
  "result",
  "knowledge",
  "comment",
]);

export function listUpdateActivity(update: InboxUpdate, now: number): Activity {
  const known = Object.hasOwn(updateKinds, update.kind)
    ? updateKinds[update.kind as keyof typeof updateKinds]
    : undefined;
  const account = update.account && !update.org && !update.space;
  const newline = update.text.indexOf("\n");
  const split =
    !update.record_title &&
    (update.kind === "space" || update.kind === "org") &&
    newline !== -1;
  return {
    id: update.id,
    updateId: update.id,
    actor: update.agent?.name ?? update.org?.name,
    actorType: update.agent ? "agent" : update.org ? "org" : undefined,
    account: account || undefined,
    by: update.agent?.name,
    text: split ? update.text.slice(0, newline) : update.text,
    title: update.record_title ?? undefined,
    taskActivity: update.task_activity || undefined,
    note: update.record_title
      ? update.text
      : split
        ? update.text.slice(newline + 1).replaceAll("\n", " · ")
        : "",
    kind: known?.[0],
    group:
      known?.[1] ??
      (update.kind === "relayed" || update.kind === "answer"
        ? "Requests"
        : undefined),
    space: update.space?.id,
    spaceInText: Boolean(update.space && spaceNamedKinds.has(update.kind)),
    minutes: (now - Date.parse(update.occurred_at)) / minute,
    unread: !update.read,
  };
}
