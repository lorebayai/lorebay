import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";

import type { InboxDecision, InboxRequest, NotMe } from "../../api/requests";
import { routePath, type RouteId } from "../../routes";
import { allowedRouteHref } from "../../shell/route-navigation";
import {
  type Activity,
  requestActivity,
} from "../../views/catch-up/notifications/inbox/activity";
import type {
  InboxDecisionBinding,
  InboxRequestActions,
} from "../../views/catch-up/notifications/inbox/inbox-model";
import {
  ageText,
  type Outcome,
  type Request,
} from "../../views/spaces/requests/request";
import type { InboxDetail, InboxFocus, InboxScope } from "../actions/inbox";
import type {
  InboxFilters,
  InboxItem,
  InboxRequestAddress,
} from "./inbox-data";

const minute = 60_000;
const verbs = {
  answer_request: "Answered",
  approve_request: "Approved",
  decline_request: "Declined",
  accept_task: "Accepted",
  return_task: "Changes requested",
  decline_task: "Declined",
  approve_knowledge: "Approved",
  decline_knowledge: "Declined",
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
    targetId: typeof targetId === "string" ? targetId : row.target.id,
    version:
      typeof version === "string" || typeof version === "number"
        ? version
        : row.target.version,
    label,
  };
}

function canInline(decision: InboxDecision) {
  return (
    !decision.requires_step_up &&
    decision.channel_limit === "ordinary" &&
    decision.operation !== "confirm_goal" &&
    decision.operation !== "ok_agent" &&
    decision.operation !== "accept_task" &&
    decision.operation !== "return_task" &&
    decision.operation !== "decline_task" &&
    decision.operation !== "approve_knowledge" &&
    decision.operation !== "decline_knowledge" &&
    decision.operation !== "approve_goal"
  );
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

export function decisionActions(row: InboxRequest): InboxRequestActions {
  const inline: Record<string, InboxDecisionBinding> = {};
  const changes: Record<
    string,
    { approve?: InboxDecisionBinding; decline?: InboxDecisionBinding }
  > = {};
  for (const decision of row.decisions) {
    const verb = operationVerb(decision.operation);
    if (!verb || !canInline(decision)) continue;
    const binding = bindingOf(row, decision);
    if (
      decision.operation === "approve_knowledge" ||
      decision.operation === "decline_knowledge"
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

export function requestView(
  row: InboxRequest,
  scope: InboxScope,
  now: number,
  focus?: Extract<InboxDetail, { kind: "request" }>,
): Request {
  const words = row.words;
  const kind = (
    {
      answer: "Question",
      approve: "Approval",
      review: "Review",
      decide: "Goal decision",
    } as const
  )[row.verb];
  const question =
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
              : row.target.title;
  const minutes = (now - Date.parse(row.asked_at)) / minute;
  const target = focus?.target;
  const space = row.space;
  const scoped = space && { namespace: scope.namespace, space: space.slug };
  const href =
    scoped && target
      ? target.kind === "knowledge"
        ? routePath("knowledge", { ...scoped, path: target.path })
        : routePath(target.kind, { ...scoped, key: target.key })
      : undefined;
  const section =
    row.target.kind === "goal"
      ? "goals"
      : row.target.kind === "knowledge"
        ? "knowledge"
        : "tasks";
  const requiresStepUp =
    focus?.canRead &&
    row.decisions.some(
      (decision) =>
        decision.operation === "ok_agent" ||
        decision.requires_step_up ||
        decision.channel_limit !== "ordinary",
    );
  const askingPerson = row.asker.kind === "person";
  return {
    id: row.id,
    kind,
    asker: row.asker.name ?? "",
    askerSponsor: row.asker.kind === "agent" ? row.asker.sponsor : undefined,
    assignedTo: row.waits_on.name,
    age: ageText(Math.floor(minutes)),
    minutes,
    question,
    target: {
      spaceId: space?.id ?? "",
      section,
      title: row.target.title,
      href,
      objectKey: row.target.key ?? undefined,
    },
    targetRequestId: row.key ?? undefined,
    blocking: row.blocking,
    meanwhile: words.meanwhile,
    options: "options" in words ? words.options : undefined,
    why: "why" in words ? words.why : undefined,
    ifNoAnswer: "if_no_answer" in words ? words.if_no_answer?.text : undefined,
    approval:
      "action" in words
        ? {
            values: words.values,
            gate: words.gate,
            preview: words.preview?.filter(
              (item): item is string => typeof item === "string",
            ),
          }
        : undefined,
    submittedVersion: "headline" in words ? words.version : undefined,
    result: "headline" in words ? { name: words.headline } : undefined,
    goalAction:
      "ask" in words
        ? "ownership"
        : "needs" in words
          ? "provide"
          : "checks" in words
            ? "confirm"
            : undefined,
    requiresStepUp,
    stepUpScope: requiresStepUp ? { spaceId: row.space?.id } : undefined,
    stepUpHref: requiresStepUp ? focus.handoff : undefined,
    note: row.fold
      ? `${String(row.fold.count)} requests`
      : row.agent_open_count
        ? `${String(row.agent_open_count)} open`
        : undefined,
    person: askingPerson,
    due: row.due ? (Date.parse(row.due) - now) / minute : undefined,
  };
}

export function resolutionOutcome(row: InboxRequest): Outcome | undefined {
  const resolution = row.resolution;
  if (!resolution) return;
  return {
    verb: operationVerb(resolution.decision) ?? "Resolved",
    actor: resolution.by?.name,
    answer: resolution.outcome,
    channel: resolution.channel,
    message: resolution.by ? undefined : resolution.outcome,
  };
}

export function reversalBinding(target: NotMe): InboxDecisionBinding {
  return target.operation === "not_me_request"
    ? {
        operation: target.operation,
        targetId: target.request.id,
        version: target.decision,
      }
    : {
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

export function requestRowActivity(
  row: InboxRequest,
  request: Request,
  now: number,
  canReverse: boolean,
): Activity {
  const outcome = resolutionOutcome(row);
  const item = requestActivity(request, outcome);
  if (!row.resolution || !item.receipt) return item;
  const target = row.resolution.not_me;
  const taken =
    target?.state === "voided"
      ? `Taken back by ${target.voided_by.name}`
      : undefined;
  return {
    ...item,
    actor: row.resolution.by?.name,
    note: row.resolution.relay?.attribution ?? row.resolution.by?.name ?? "",
    after: taken,
    minutes: (now - Date.parse(row.resolution.resolved_at)) / minute,
    receipt: {
      ...item.receipt,
      reply: row.resolution.relay?.quote ?? undefined,
      ...(canReverse ? receiptReversal(target) : {}),
    },
  };
}

const updateKinds = {
  result: ["Result", "Results and tasks"],
  task: ["Task", "Results and tasks"],
  knowledge: ["Knowledge", "Results and tasks"],
  goal: ["Goal", "Goals"],
  space: ["Space", "People and spaces"],
  org: ["Org", "People and spaces"],
  comment: ["Reply", "People and spaces"],
  security: ["Security", "Security"],
} as const;

export function updateActivity(
  update: Extract<InboxItem, { update: unknown }>["update"],
  now: number,
  base: string,
  detail?: Extract<InboxDetail, { kind: "update" }>,
): Activity {
  const known = Object.hasOwn(updateKinds, update.kind)
    ? updateKinds[update.kind as keyof typeof updateKinds]
    : undefined;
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
  const target = show?.not_me;
  const canReverse =
    nav &&
    !show?.account &&
    (show?.space || target?.operation === "not_me_request");
  const receipt = target && {
    verb: target.state === "voided" ? "Taken back" : "",
    text: target.state === "voided" ? `by ${target.voided_by.name}` : "",
    channel: "",
    ...(canReverse ? receiptReversal(target) : {}),
  };
  const action = show?.action;
  const href = action && link(action.url);
  return {
    id: update.id,
    updateId: update.id,
    actor: update.agent?.name,
    text: show?.text ?? update.text,
    note: update.space?.name ?? "",
    kind: known?.[0],
    group:
      known?.[1] ??
      (update.kind === "relayed" || update.kind === "answer"
        ? "Requests"
        : undefined),
    space: update.space?.id,
    minutes: (now - Date.parse(update.occurred_at)) / minute,
    unread: !update.read,
    href: link(show?.short_link, [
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
  anchor: number,
  minutes: number,
  timeZone?: string,
) {
  const date = new Date(anchor - minutes * minute);
  const day = new Intl.DateTimeFormat("en-US", {
    month: "long",
    day: "numeric",
    timeZone,
  });
  const clock = new Intl.DateTimeFormat("en-US", {
    hour: "numeric",
    minute: "2-digit",
    timeZone,
  });
  return {
    day: day.format(date),
    label: `${day.format(date)} · ${clock.format(date)}`,
    clock: clock.format(date),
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
  ["requests", "Requests"],
  ["results_and_tasks", "Results and tasks"],
  ["goals", "Goals"],
  ["people_and_spaces", "People and spaces"],
  ["security", "Security"],
];
const requestChoices = [
  ["question", "Questions"],
  ["approval", "Approvals"],
  ["result", "Results"],
  ["proposal", "Proposals"],
  ["achievement", "Achievements"],
  ["ownership", "Ownership"],
  ["blocked", "Blocked"],
];

export function filterFields(
  tab: InboxFilters["tab"],
  spaces: readonly { slug: string; name: string; count: number }[],
  agents: ReadonlyMap<string, { label: string; count: number }>,
  kinds: ReadonlyMap<string, number>,
  unread: number,
): FilterField[] {
  return [
    {
      id: "space",
      label: "Space",
      options: spaces.map(({ slug, name, count }) => ({
        value: slug,
        label: name,
        count,
      })),
    },
    {
      id: "kind",
      label: "Kind",
      options: (tab === "all" ? updateChoices : requestChoices).flatMap(
        ([value, label]) =>
          value
            ? [
                {
                  value,
                  label,
                  count: kinds.get(tab === "all" ? (label ?? "") : value) ?? 0,
                },
              ]
            : [],
      ),
    },
    {
      id: "agent",
      label: "Agent",
      options: [...agents].map(([value, choice]) => ({ value, ...choice })),
    },
    ...(tab === "all"
      ? [
          {
            id: "unread",
            label: "Unread",
            options: [{ value: "yes", label: "Unread", count: unread }],
          },
        ]
      : []),
  ];
}

export function readFocus(item: InboxItem): InboxFocus {
  return "row" in item
    ? { request: asRequestAddress(item.row) }
    : { update: item.update.id };
}
