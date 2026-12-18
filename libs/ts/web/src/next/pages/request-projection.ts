import type { KindActor } from "@lorebay/ui/kind-mark";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import type { PersonRequestDetail } from "../../api/requests";
import { routePath } from "../../routes";
import { basedRouteHref } from "../../shell/route-navigation";
import {
  ageText,
  type Outcome,
  type Receipt,
  type Request,
  type Target,
} from "../../views/spaces/requests/request";
import { activityTime, operationVerb } from "./inbox-projection";

const minute = 60_000;

export type RequestWriteTarget = {
  namespace: string;
  space?: string;
  request: string;
};

export type FocusedRequestHold = {
  optionId: string;
  optionLabel: string;
  remainingMs: number;
};

export type FocusedRequestModel = {
  id: string;
  key?: string;
  namespace: string;
  spaceSlug?: string;
  status: PersonRequestDetail["status"];
  request: Request;
  actor: KindActor;
  space?: { href: string; label: string };
  provenance: readonly ProvenanceSegment[];
  allowedVerbs: readonly string[];
  decisionVersions: Readonly<{
    answer?: number;
    approve?: number;
    decline?: number;
  }>;
  hold?: FocusedRequestHold;
  outcome?: Outcome;
  receipt?: Receipt;
  notice?: Receipt;
  writeTarget: RequestWriteTarget;
};

const decisionVerbByOperation: Readonly<Record<string, string>> = {
  answer_request: "Answered",
  approve_request: "Approved",
  decline_request: "Declined",
};

function requestKind(kind: string): Request["kind"] {
  switch (kind) {
    case "question":
      return "Question";
    case "approval":
      return "Approval";
    case "result":
      return "Review";
    case "blocked_goal":
    case "proposal":
      return "Goal decision";
    default:
      return "Approval";
  }
}

function decisionChannelText(channel: string | null | undefined): string {
  if (channel === "web") return "on the web";
  return channel ? channel : "CLI";
}

function clockAt(iso: string, timeZone: string, now: number): string {
  const parsed = Date.parse(iso);
  if (!Number.isFinite(parsed)) return "";
  return activityTime(now, Math.max(0, (now - parsed) / minute), timeZone)
    .clock;
}

function buildTarget(
  req: PersonRequestDetail,
  ctx: { webBase: string; namespace: string },
): Target {
  const spaceSlug = req.space?.slug;
  const spaceId = req.space?.id ?? "";
  if (req.task && spaceSlug) {
    return {
      spaceId,
      section: "tasks",
      objectKey: req.task.key,
      title: req.target?.title ?? req.task.key,
      href: basedRouteHref(ctx.webBase, "task", {
        namespace: ctx.namespace,
        space: spaceSlug,
        key: req.task.key,
      }),
    };
  }
  if (req.target) {
    const section: Target["section"] =
      req.target.kind === "goal"
        ? "goals"
        : req.target.kind === "entry" || req.target.kind === "knowledge"
          ? "knowledge"
          : "tasks";
    let href: string | undefined;
    if (spaceSlug) {
      if (req.target.kind === "task" && req.target.key) {
        href = basedRouteHref(ctx.webBase, "task", {
          namespace: ctx.namespace,
          space: spaceSlug,
          key: req.target.key,
        });
      } else if (req.target.kind === "goal" && req.target.key) {
        href = basedRouteHref(ctx.webBase, "goal", {
          namespace: ctx.namespace,
          space: spaceSlug,
          key: req.target.key,
        });
      } else if (
        (req.target.kind === "entry" || req.target.kind === "knowledge") &&
        req.target.path
      ) {
        href = basedRouteHref(ctx.webBase, "knowledge", {
          namespace: ctx.namespace,
          space: spaceSlug,
          path: req.target.path,
        });
      }
    }
    return {
      spaceId,
      section,
      objectKey: req.target.key ?? undefined,
      title: req.target.title,
      href,
    };
  }
  return {
    spaceId,
    section: "tasks",
    title: req.space ? "" : "Direct request",
  };
}

function buildResolvedState(
  req: PersonRequestDetail,
  ctx: { timeZone: string; now: number },
): { outcome?: Outcome; receipt?: Receipt } {
  const res = req.resolution;
  if (!res) return {};

  const outcome: Outcome = {
    verb: operationVerb(res.decision) ?? "Resolved",
    actor: res.by?.name,
    answer: res.outcome,
    channel: res.channel,
    message: res.by ? undefined : res.outcome,
  };

  const actorName = res.by?.name ?? req.decided_by ?? "Someone";
  const when = clockAt(res.resolved_at, ctx.timeZone, ctx.now);
  const detail = `${actorName} · ${decisionChannelText(res.channel)}`;
  const pickedUp = req.receipts?.picked_up_at
    ? clockAt(req.receipts.picked_up_at, ctx.timeZone, ctx.now)
    : undefined;

  let words: string;
  if (req.kind === "question") {
    words = `${actorName} answered “${res.outcome}”`;
  } else if (res.decision === "decline_request") {
    words =
      res.outcome && res.outcome !== "Declined"
        ? `${actorName} declined: “${res.outcome}”`
        : `${actorName} declined`;
  } else {
    const verb = operationVerb(res.decision);
    const verbText =
      verb === "Changes requested"
        ? "requested changes"
        : (verb ?? "Resolved").toLowerCase();
    words =
      res.outcome && res.outcome !== verb && res.outcome !== "Returned"
        ? `${actorName} ${verbText}: “${res.outcome}”`
        : `${actorName} ${verbText}`;
  }

  return {
    outcome,
    receipt: {
      words,
      detail,
      when,
      trail:
        req.kind === "question"
          ? {
              answered: when,
              ...(pickedUp ? { pickedUp } : {}),
            }
          : undefined,
    },
  };
}

export function isSupportedFocusedRequest(
  req: Pick<PersonRequestDetail, "kind">,
): boolean {
  return req.kind === "question" || req.kind === "approval";
}

export function projectFocusedRequest(
  req: PersonRequestDetail,
  ctx: {
    webBase: string;
    now: number;
    timeZone: string;
    namespace: string;
  },
): FocusedRequestModel {
  const createdMs = Date.parse(req.created_at);
  const minutes = Number.isFinite(createdMs)
    ? Math.max(0, Math.round((ctx.now - createdMs) / minute))
    : 0;
  const age = ageText(minutes);

  const requesterName = req.requester_agent_name ?? req.requested_by;
  const actor: KindActor = req.requester_agent_id
    ? { name: requesterName, type: "agent", tint: 1 }
    : { name: requesterName, type: "person" };

  const provenance: ProvenanceSegment[] = req.requester_agent_id
    ? [
        {
          kind: "agent",
          name: requesterName,
          forName:
            req.requested_by !== requesterName ? req.requested_by : undefined,
        },
      ]
    : [{ kind: "text", text: requesterName }];

  const space = req.space
    ? {
        href:
          basedRouteHref(ctx.webBase, "space", {
            namespace: ctx.namespace,
            space: req.space.slug,
          }) ??
          routePath("space", {
            namespace: ctx.namespace,
            space: req.space.slug,
          }),
        label: req.space.name,
      }
    : undefined;

  const target = buildTarget(req, ctx);
  const kind = requestKind(req.kind);
  const words = req.words;

  const questionText =
    words && "question" in words
      ? words.question
      : words && "action" in words
        ? words.action
        : words && "ask" in words
          ? words.ask
          : words && "needs" in words
            ? words.needs
            : words && "headline" in words
              ? words.headline
              : (req.target?.title ?? "Request");

  const options =
    words && "options" in words
      ? words.options.map((option) => ({
          id: option.id,
          label: option.label,
          recommended: option.recommended || undefined,
        }))
      : undefined;

  const why = words && "why" in words ? (words.why ?? undefined) : undefined;
  const ifNoAnswer =
    words && "if_no_answer" in words ? words.if_no_answer?.text : undefined;
  const due =
    words && "if_no_answer" in words && words.if_no_answer
      ? (Date.parse(words.if_no_answer.by) - ctx.now) / minute
      : undefined;

  const approval =
    kind === "Approval" && words && "values" in words
      ? { values: words.values }
      : undefined;

  const decisionVersions: {
    answer?: number;
    approve?: number;
    decline?: number;
  } = {};
  const allowedVerbs: string[] = [];
  if (req.status === "pending") {
    for (const decision of req.decisions) {
      const verb = decisionVerbByOperation[decision.operation];
      if (verb && !allowedVerbs.includes(verb)) allowedVerbs.push(verb);
      const version =
        typeof decision.bound.version === "number"
          ? decision.bound.version
          : undefined;
      if (decision.operation === "answer_request") {
        decisionVersions.answer = version;
      } else if (decision.operation === "approve_request") {
        decisionVersions.approve = version;
      } else if (decision.operation === "decline_request") {
        decisionVersions.decline = version;
      }
    }
  }

  let hold: FocusedRequestHold | undefined;
  let notice: Receipt | undefined;
  let outcome: Outcome | undefined;
  let receipt: Receipt | undefined;

  if (
    req.status === "pending" &&
    req.hold?.kind === "pick" &&
    req.hold.state === "held"
  ) {
    const remainingMs = Math.max(
      0,
      Date.parse(req.hold.deadline) - Date.parse(req.hold.server_time),
    );
    hold = {
      optionId: req.hold.option.id,
      optionLabel: req.hold.option.label,
      remainingMs,
    };
    outcome = { verb: "Answered", answer: req.hold.option.label };
  } else if (
    req.status === "resolved" ||
    req.status === "approved" ||
    req.status === "rejected"
  ) {
    ({ outcome, receipt } = buildResolvedState(req, ctx));
    if (req.hold?.kind === "pick" && req.hold.state === "beaten") {
      notice = {
        words: `Already answered by ${req.hold.beaten_by.by.name}`,
        detail: decisionChannelText(req.hold.beaten_by.channel),
        when: clockAt(req.hold.beaten_by.at, ctx.timeZone, ctx.now),
      };
    }
  } else if (req.status === "withdrawn") {
    notice = {
      words: "Request withdrawn",
      detail: req.reason ?? req.cause ?? "The asker withdrew this request.",
      when: req.decided_at
        ? clockAt(req.decided_at, ctx.timeZone, ctx.now)
        : "",
    };
  } else if (req.status === "stale") {
    notice = {
      words: "Request no longer applies",
      detail:
        req.reason ??
        (req.task
          ? `${req.task.key} changed before this was answered.`
          : "The target changed before this was answered."),
      when: req.decided_at
        ? clockAt(req.decided_at, ctx.timeZone, ctx.now)
        : "",
    };
  }

  const key = req.key ?? undefined;
  const request: Request = {
    id: key ?? req.id,
    kind,
    asker: requesterName,
    askerSponsor:
      req.requester_agent_id && req.requested_by !== requesterName
        ? req.requested_by
        : undefined,
    age,
    minutes,
    blocking: req.blocking,
    target,
    question: questionText,
    options,
    why,
    meanwhile: words?.meanwhile ?? undefined,
    ifNoAnswer,
    due: due !== undefined && Number.isFinite(due) ? due : undefined,
    person: !req.requester_agent_id,
    approval,
    targetRequestId: key,
  };

  return {
    id: req.id,
    key,
    namespace: ctx.namespace,
    spaceSlug: req.space?.slug,
    status: req.status,
    request,
    actor,
    space,
    provenance,
    allowedVerbs,
    decisionVersions,
    hold,
    outcome,
    receipt,
    notice,
    writeTarget: {
      namespace: ctx.namespace,
      space: req.space?.slug,
      request: key ?? req.id,
    },
  };
}
