import { personInitials } from "@lorebay/ui/person-initials";
import type { Translate } from "@lorebay/ui/messages";
import type { KindActor } from "@lorebay/ui/kind-mark";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { formats } from "@lorebay/ui/format";
import { personLabel } from "@lorebay/ui/person-label";
import { agentName } from "../../agent-name";
import type { DecisionReview } from "../../api/decision-review";
import {
  requiresInboxHandoff,
  type PersonRequestDetail,
} from "../../api/requests";
import {
  isAgentJoinRequest,
  requestAskerName,
  knowledgeProposalName,
} from "../../tables/request-name";
import { isKnowledgeProposal } from "../../tables/request-notice";
import { hasReview } from "../../tables/review-decision";
import { isReleased } from "../../capabilities";
import { relayProvenance } from "../../relay-provenance";
import { routePath } from "../../routes";
import {
  basedRouteHref,
  routeIsVisible,
  type RouteNavigation,
} from "../../shell/route-navigation";
import {
  spaceOnlyTarget,
  type Outcome,
  type Receipt,
  type Request,
  type Target,
} from "../../views/spaces/requests/request";
import { decisionChannel } from "../../views/spaces/requests/goal-outcome";
import { spaceFileDownloadHref } from "./files-data";
import { approvalPayment } from "./inbox-projection";
import { activityTime, ifNoAnswerBy, verbForRequest } from "./inbox-projection";
import { movedReasonForRequest } from "./request-move";
import {
  knowledgeBatchOutcome,
  withdrawnBatchDecisions,
} from "../../views/spaces/requests/knowledge-batch-receipt";

const minute = 60_000;

export type RequestWriteTarget = {
  namespace: string;
  space?: string;
  request: string;
};

export type FocusedRequestHold = {
  id: string;
  optionId: string;
  optionLabel: string;
  remainingMs: number;
};

export type FocusedRequestNotMeHold = {
  id: string;
  decisionId: string;
  remainingMs: number;
};

export type FocusedRequestNotMe = {
  decisionId: string;
  mode: "hold" | "preview";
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
    /** The mark of a change as it was read, which approving it sends back. */
    approvePreview?: string;
    decline?: number;
  }>;
  hold?: FocusedRequestHold;
  notMe?: FocusedRequestNotMe;
  notMeHold?: FocusedRequestNotMeHold;
  outcome?: Outcome;
  receipt?: Receipt;
  notice?: Receipt;
  staleDecisionText?: string;
  readOnlyHint?: string;
  waitsOnReader: boolean;
  erasedKnowledge?: true;
  knowledge: Readonly<Record<string, { approve?: string; decline?: string }>>;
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
    case "ownership":
    case "proposal":
      return "Goal decision";
    default:
      return "Approval";
  }
}

const decisionCodes = {
  Answered: "answered",
  Approved: "approved",
  Declined: "declined",
  Accepted: "accepted",
  "Changes requested": "requestedChanges",
  Dismissed: "dismissed",
  Confirmed: "confirmed",
  "Not yet": "notYet",
  Provided: "provided",
  Acknowledged: "acknowledged",
  "Handed off": "handedOff",
  Reassigned: "reassigned",
  Resolved: "resolved",
} as const;

type Times = { locale: string; timeZone: string; now: number };

function clockAt(iso: string, { locale, timeZone, now }: Times): string {
  const parsed = Date.parse(iso);
  if (!Number.isFinite(parsed)) return "";
  return activityTime(
    locale,
    now,
    Math.max(0, (now - parsed) / minute),
    timeZone,
  ).clock;
}

function buildTarget(
  t: Translate,
  req: PersonRequestDetail,
  ctx: {
    webBase: string;
    namespace: string;
    reader?: string;
    task?: { key: string; title: string };
  },
): Target {
  const spaceSlug = req.space?.slug;
  const spaceId = req.space?.id ?? "";
  if (req.task && spaceSlug) {
    const knowledge = isKnowledgeProposal(req);
    return {
      spaceId,
      section: "tasks",
      objectKey: knowledge ? (ctx.task?.key ?? req.task.key) : req.task.key,
      title: knowledge
        ? (ctx.task?.title ?? req.task.key)
        : (req.target?.title ?? req.task.key),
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
        (req.target.path || req.kind === "approval")
      ) {
        href = basedRouteHref(ctx.webBase, "knowledge", {
          namespace: ctx.namespace,
          space: spaceSlug,
          path: req.kind === "approval" ? req.target.id : req.target.path,
        });
      }
    }
    return {
      spaceId,
      section,
      objectKey: req.target.key ?? undefined,
      title:
        req.kind === "approval" &&
        (req.target.kind === "entry" || req.target.kind === "knowledge") &&
        req.target.path
          ? req.target.path
          : req.target.title,
      href,
    };
  }
  return spaceOnlyTarget(
    t,
    spaceId,
    requestAskerName(t, req, ctx.reader),
    requestKind(req.kind),
  );
}

type Said = ReturnType<typeof decisionChannel> & {
  actor: "you" | "named" | "someone";
  name: string;
  when: string;
};

const isolate = (value: string) => `\u2068${value}\u2069`;

type StaleDecisionRequest = {
  key: string | null;
  kind: string;
  asker?: { kind: string };
  target?: { kind: string } | null;
  resolution: {
    by: { id: string; name: string } | null;
    resolved_at: string;
    channel: string;
    channel_code?: string | null;
    channel_values?: Record<string, unknown>;
    decision: string;
    outcome: string;
    outcome_bare?: boolean;
    result_decline_detail?: string;
  } | null;
};

const verdictDecisions = new Set([
  "accept_task",
  "return_task",
  "decline_task",
]);

function resolutionActor(
  res: NonNullable<StaleDecisionRequest["resolution"]>,
  reader?: string,
) {
  if (!res.by) return undefined;
  return {
    actor:
      reader && res.by.id === reader
        ? ("you" as const)
        : res.by.name.trim()
          ? ("named" as const)
          : ("someone" as const),
    name: res.by.name,
  };
}

/** Says who decided a request, where, when, and with what, for a stale write refusal. */
export function staleDecisionText(
  t: Translate,
  req: StaleDecisionRequest,
  ctx: Times & { reader?: string },
): string | undefined {
  const res = req.resolution;
  if (!res) return undefined;
  const when = clockAt(res.resolved_at, ctx);
  const where = res.by ? decisionChannel(res) : undefined;
  const who = resolutionActor(res, ctx.reader);
  const reason = verdictDecisions.has(res.decision)
    ? res.result_decline_detail?.trim() || undefined
    : res.outcome && !res.outcome_bare
      ? res.outcome
      : undefined;
  const base = {
    keyed: req.key === null ? "no" : "yes",
    key: req.key ?? "",
    timed: when ? "yes" : "no",
    when,
  };
  if (who && where) {
    const values = {
      ...base,
      ...where,
      ...who,
      name: who.name ? isolate(who.name) : "",
    };
    if (req.kind === "question" && res.decision !== "decline_request") {
      const answered = { ...values, outcome: isolate(res.outcome) };
      return who.actor === "you"
        ? t("web.requestProjection.stale.answeredByYou", answered)
        : t("web.requestProjection.stale.answeredBy", answered);
    }
    const verb = verbForRequest(req, res.decision) ?? "Resolved";
    const decided = {
      ...values,
      decision: decisionCodes[verb],
      reasoned: reason ? "yes" : "no",
      reason: reason ? isolate(reason) : "",
    };
    return who.actor === "you"
      ? t("web.requestProjection.stale.decidedByYou", decided)
      : t("web.requestProjection.stale.decidedBy", decided);
  }
  const verb = verbForRequest(req, res.decision) ?? "Resolved";
  return t("web.requestProjection.stale.decidedWithoutActor", {
    ...base,
    decision: decisionCodes[verb],
    reasoned: reason ? "yes" : "no",
    reason: reason ? isolate(reason) : "",
  });
}

function buildResolvedState(
  t: Translate,
  req: PersonRequestDetail,
  ctx: Times & { reader?: string },
): {
  outcome?: Outcome;
  receipt?: Receipt;
  staleDecisionText?: string;
  notMe?: FocusedRequestNotMe;
  notMeHold?: FocusedRequestNotMeHold;
} {
  const res = req.resolution;
  if (!res) return {};

  const batch = knowledgeBatchOutcome(t, req, res);
  const former = new Set(
    req.proposals.flatMap((proposal) =>
      proposal.decided_by_former ? [proposal.id] : [],
    ),
  );
  const isReader = Boolean(ctx.reader && res.by?.id === ctx.reader);
  const verb = batch
    ? "Resolved"
    : (verbForRequest(req, res.decision) ?? "Resolved");
  const outcome: Outcome = batch
    ? {
        verb,
        actor: isReader ? undefined : res.by?.name,
        answer: batch.summary,
        channel: res.channel,
        message: batch.summary,
        knowledgeDecisions: batch.decisions.map((decision) =>
          decision.actor && former.has(decision.id)
            ? {
                ...decision,
                actor: personLabel(t, { name: decision.actor, former: true }),
              }
            : decision,
        ),
        closingKnowledgeDecision: batch.closing,
      }
    : {
        verb,
        actor: isReader ? undefined : res.by?.name,
        answer: res.outcome_bare ? "" : res.outcome,
        channel: res.channel,
        message: res.by ? undefined : res.outcome,
      };
  const when = clockAt(res.resolved_at, ctx);
  const stale = staleDecisionText(t, req, ctx);
  const who = resolutionActor(res, ctx.reader);
  // The server decided, so no person or channel can be named: its words are the receipt.
  if (!who)
    return {
      outcome,
      staleDecisionText: stale,
      receipt: { words: res.outcome, when },
    };

  const where = decisionChannel(res);
  const said: Said = {
    ...where,
    ...who,
    when,
  };
  const pickedUp = req.receipts?.picked_up_at
    ? clockAt(req.receipts.picked_up_at, ctx)
    : undefined;

  const values = {
    ...said,
    name: res.by && said.name ? isolate(personLabel(t, res.by)) : "",
    outcome: isolate(res.outcome),
  };
  let words: string;
  if (batch) {
    words = batch.closing;
  } else if (req.kind === "question" && res.decision !== "decline_request") {
    words = t("web.requests.resolved.answered", values);
  } else if (req.kind !== "question" && res.decision === "decline_request") {
    words =
      res.outcome && !res.outcome_bare
        ? t("web.requests.resolved.declinedWith", values)
        : t("web.requests.resolved.declined", values);
  } else {
    const decided = {
      ...values,
      decision: decisionCodes[verb],
    };
    words =
      res.outcome && !res.outcome_bare
        ? t("web.requests.resolved.decidedWith", decided)
        : t("web.requests.resolved.decided", decided);
  }

  const target = res.not_me;
  const detail =
    (!batch &&
      formats(ctx.locale).list(
        [
          relayProvenance(
            t("web.requests.channel.words", where),
            res.relay?.attribution ?? undefined,
          ),
          target?.state === "voided" &&
            !res.outcome_names_take_back &&
            t("web.requests.notMe.takenBackBy", {
              name: `\u2068${target.voided_by.name}\u2069`,
            }),
          res.relay?.quote &&
            t("web.requests.notMe.said", {
              name: `\u2068${res.relay.sponsor.name}\u2069`,
              quote: `\u2068${res.relay.quote}\u2069`,
            }),
        ].filter((part): part is string => Boolean(part)),
        "dot",
      )) ||
    undefined;

  const notMe =
    !batch &&
    req.space !== null &&
    target?.operation === "not_me_request" &&
    target.state === "available"
      ? { decisionId: target.decision, mode: target.mode }
      : undefined;
  const notMeHold =
    !batch &&
    req.space !== null &&
    target?.operation === "not_me_request" &&
    target.state === "held"
      ? {
          id: target.hold.id,
          decisionId: target.decision,
          remainingMs: Math.max(
            0,
            Date.parse(target.hold.deadline) -
              Date.parse(target.hold.server_time),
          ),
        }
      : undefined;

  return {
    outcome,
    notMe,
    notMeHold,
    staleDecisionText: stale,
    receipt: {
      words,
      detail,
      when,
      trail:
        req.kind === "question" &&
        res.decision !== "decline_request" &&
        pickedUp
          ? {
              answered: when,
              pickedUp,
            }
          : undefined,
    },
  };
}

export function isSupportedFocusedRequest(
  req: Pick<
    PersonRequestDetail,
    "kind" | "decisions" | "agent_join" | "resolution"
  >,
): boolean {
  if (req.kind === "question") return true;
  if (req.kind !== "approval") return false;
  return !isAgentJoinRequest(req);
}

/** Whether a request opens beside its space's Overview. The space's page and the request's page both ask this, so neither sends a reader back to the other. */
export function opensOnOverview(
  req: PersonRequestDetail,
  navigation: Pick<RouteNavigation, "released" | "restrictedTo" | "pageRoutes">,
): boolean {
  return (
    isReleased("focused_view", navigation.released) &&
    isReleased("overview", navigation.released) &&
    routeIsVisible(navigation, "space") &&
    req.space !== null &&
    !req.target &&
    !req.task &&
    req.proposals.length === 0 &&
    isSupportedFocusedRequest(req)
  );
}

export function takenBackWords(
  t: Translate,
  decisions: PersonRequestDetail["taken_back_decisions"],
) {
  return decisions?.map((decision) => ({
    id: decision.id,
    words: t("web.requests.notMe.earlierDecision", {
      outcome: isolate(decision.outcome),
      takenBack: t("web.requests.notMe.takenBackBy", {
        name: isolate(decision.voided_by.name),
      }),
    }),
  }));
}

export function projectFocusedRequest(
  t: Translate,
  req: PersonRequestDetail,
  ctx: {
    webBase: string;
    locale: string;
    now: number;
    timeZone: string;
    namespace: string;
    namespaceId: string;
    reader?: string;
    task?: { key: string; title: string };
    knowledge?: DecisionReview | { detail: string };
    knowledgeEntries?: Request["knowledgeEntries"];
  },
): FocusedRequestModel {
  const createdMs = Date.parse(req.created_at);
  const minutes = Number.isFinite(createdMs)
    ? Math.max(0, Math.round((ctx.now - createdMs) / minute))
    : 0;
  const age = formats(ctx.locale).age(minutes);

  const bareName = req.requester_agent_name;
  const requesterName = requestAskerName(t, req, ctx.reader);
  const askedBy =
    req.asker?.kind === "person"
      ? personLabel(t, { name: requesterName, former: req.asker.former })
      : bareName
        ? agentName(t, bareName, req.asker?.sponsor, ctx.reader)
        : requesterName;
  const harness =
    req.asker?.kind === "agent" ? req.asker.vendor?.name : undefined;
  const actor: KindActor = req.requester_agent_id
    ? {
        name: requesterName,
        type: "agent",
        tint: 1,
        initial: personInitials(bareName ?? requesterName, 1),
        ...(harness ? { harness } : {}),
      }
    : { name: requesterName, type: "person" };

  const provenance: ProvenanceSegment[] = req.requester_agent_id
    ? [
        {
          kind: "agent",
          name: askedBy,
          bareName: bareName ?? undefined,
          harness: harness ? { harness } : undefined,
        },
      ]
    : [{ kind: "text", text: askedBy }];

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

  const target = buildTarget(t, req, ctx);
  const knowledgeProposal = isKnowledgeProposal(req);
  const kind = knowledgeProposal ? "Review" : requestKind(req.kind);
  const words = req.words;

  const asked =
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
              : undefined;
  const composed = knowledgeProposal || asked === undefined;
  const questionText = knowledgeProposal
    ? knowledgeProposalName(t, req, ctx.reader)
    : (asked ?? req.target?.title ?? t("web.requests.name.request"));

  const options =
    words && "options" in words
      ? words.options.map((option) => ({
          id: option.id,
          label: option.label,
          recommended: option.recommended || undefined,
        }))
      : undefined;
  const optionOnly =
    (words && "take_option_id" in words && Boolean(words.take_option_id)) ||
    undefined;

  const why = words && "why" in words ? (words.why ?? undefined) : undefined;
  const ifNoAnswer =
    words && "if_no_answer" in words ? words.if_no_answer?.text : undefined;
  const ifNoAnswerAt =
    words && "if_no_answer" in words ? words.if_no_answer?.by : undefined;
  const due = ifNoAnswerAt
    ? (Date.parse(ifNoAnswerAt) - ctx.now) / minute
    : undefined;
  const ifNoAnswerTime = ifNoAnswerBy(
    ifNoAnswerAt,
    ctx.locale,
    ctx.now,
    ctx.timeZone,
  );

  const approval =
    kind === "Approval" && words && "values" in words
      ? {
          values: words.values,
          gate: words.gate,
          file:
            req.space && words.file
              ? {
                  id: words.file.id,
                  versionId: words.file.version_id,
                  versionNumber: words.file.version_number,
                  name: words.file.name,
                  sizeBytes: words.file.size_bytes,
                  fileKind: words.file.file_kind,
                  downloadHref: spaceFileDownloadHref(
                    ctx.webBase,
                    {
                      namespace: ctx.namespace,
                      spaceId: req.space.id,
                      spaceSlug: req.space.slug,
                    },
                    words.file.id,
                    words.file.version_number,
                  ),
                }
              : undefined,
        }
      : undefined;
  const payment =
    kind === "Approval" && words && "values" in words
      ? approvalPayment(words.values)
      : {};
  const serverWorded =
    words && "values" in words
      ? Boolean(words.server_worded) || undefined
      : undefined;
  const serverActed =
    words && "values" in words
      ? Boolean(words.server_acted) || undefined
      : undefined;
  const agentJoin = isAgentJoinRequest(req) || undefined;

  const decisionVersions: {
    answer?: number;
    approve?: number;
    approvePreview?: string;
    decline?: number;
  } = {};
  const allowedVerbs: string[] = [];
  const knowledge: Record<string, { approve?: string; decline?: string }> = {};
  const knowledgeResult = ctx.knowledge;
  const review =
    knowledgeResult && "kind" in knowledgeResult ? knowledgeResult : undefined;
  const reviewError =
    knowledgeResult && "detail" in knowledgeResult
      ? knowledgeResult.detail
      : undefined;
  if (req.status === "pending") {
    for (const decision of req.decisions) {
      const verb =
        verbForRequest(req, decision.operation) ??
        decisionVerbByOperation[decision.operation];
      if (verb && !allowedVerbs.includes(verb)) allowedVerbs.push(verb);
      const version =
        typeof decision.bound.version === "number"
          ? decision.bound.version
          : undefined;
      if (decision.operation === "answer_request") {
        decisionVersions.answer = version;
      } else if (decision.operation === "approve_request") {
        decisionVersions.approve = version;
        if (typeof decision.bound.preview === "string") {
          decisionVersions.approvePreview = decision.bound.preview;
        }
      } else if (decision.operation === "decline_request") {
        decisionVersions.decline = version;
      } else if (
        decision.operation === "approve_knowledge" ||
        decision.operation === "decline_knowledge"
      ) {
        const proposal = decision.bound.proposal;
        const hash = decision.bound.hash;
        if (typeof proposal !== "string" || typeof hash !== "string") continue;
        if (!hasReview(decision, review, req.words)) continue;
        const entry = (knowledge[proposal] ??= {});
        if (decision.operation === "approve_knowledge") {
          if (!requiresInboxHandoff(decision)) entry.approve = hash;
        } else {
          entry.decline = hash;
        }
      }
    }
  }

  let hold: FocusedRequestHold | undefined;
  let notMe: FocusedRequestNotMe | undefined;
  let notMeHold: FocusedRequestNotMeHold | undefined;
  let notice: Receipt | undefined;
  let outcome: Outcome | undefined;
  let receipt: Receipt | undefined;
  let staleDecisionText: string | undefined;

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
      id: req.hold.id,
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
    ({ outcome, receipt, staleDecisionText, notMe, notMeHold } =
      buildResolvedState(t, req, ctx));
    if (req.hold?.kind === "pick" && req.hold.state === "beaten") {
      const beatenByReader = Boolean(
        ctx.reader && req.hold.beaten_by.by.id === ctx.reader,
      );
      const beatenWhere = decisionChannel(req.hold.beaten_by);
      notice = {
        words: beatenByReader
          ? t("web.requestProjection.notice.answeredByYou")
          : t("web.requestProjection.notice.answeredBy", {
              name: isolate(personLabel(t, req.hold.beaten_by.by)),
            }),
        detail:
          beatenWhere.channel === "none"
            ? undefined
            : t("web.requests.channel.words", beatenWhere),
        when: clockAt(req.hold.beaten_by.at, ctx),
      };
    }
  } else if (req.status === "withdrawn") {
    const knowledgeDecisions = withdrawnBatchDecisions(t, req);
    if (knowledgeDecisions)
      outcome = { verb: "Withdrawn", answer: "", knowledgeDecisions };
    notice = {
      words: t("web.requestProjection.notice.withdrawn"),
      detail:
        req.reason ??
        req.cause ??
        (req.decided_by === null && req.key
          ? t("web.requestProjection.notice.keyWithdrawn", { key: req.key })
          : t("web.requestProjection.notice.askerWithdrew")),
      when: req.decided_at ? clockAt(req.decided_at, ctx) : "",
    };
  } else if (req.status === "stale") {
    notice = {
      words: t("web.requestProjection.notice.noLongerApplies"),
      detail:
        req.reason ??
        (req.task
          ? t("web.requestProjection.notice.changed", { key: req.task.key })
          : t("web.requestProjection.notice.targetChanged")),
      when: req.decided_at ? clockAt(req.decided_at, ctx) : "",
    };
  }

  const key = req.key ?? undefined;
  const asker = bareName ?? requesterName;
  const request: Request = {
    id: key ?? req.id,
    recordId: req.id,
    kind,
    asker,
    askerLabel: requesterName,
    askerHarness: harness,
    askerSponsor:
      req.requester_agent_id && req.requested_by !== asker
        ? req.requested_by
        : undefined,
    age,
    minutes,
    blocking: req.blocking,
    taskFinished: req.task?.state === "done" || undefined,
    takenBackDecisions: takenBackWords(t, req.taken_back_decisions),
    movedReason: movedReasonForRequest(
      t,
      req.status === "pending",
      req.hand_offs,
      ctx.reader,
    ),
    target,
    question: questionText,
    composed: composed || undefined,
    options,
    optionOnly,
    why,
    meanwhile: words?.meanwhile ?? undefined,
    alreadyHolds: req.already_holds ?? undefined,
    ifNoAnswer,
    ifNoAnswerBy: ifNoAnswerTime,
    due: due !== undefined && Number.isFinite(due) ? due : undefined,
    person: !req.requester_agent_id,
    approval,
    ...payment,
    serverWorded,
    serverActed,
    agentJoin,
    targetRequestId: key,
    review,
    reviewError,
    ...(ctx.knowledgeEntries ? { knowledgeEntries: ctx.knowledgeEntries } : {}),
  };

  const readOnlyHint =
    req.status === "pending" &&
    allowedVerbs.length === 0 &&
    (!knowledgeProposal || Object.keys(knowledge).length === 0) &&
    req.waits_on &&
    (!ctx.reader || req.waits_on.id !== ctx.reader)
      ? req.kind === "question"
        ? t("web.requestProjection.onlyCanAnswer.answer", {
            name: req.waits_on.name,
          })
        : t("web.requestProjection.onlyCanAnswer.decide", {
            name: req.waits_on.name,
          })
      : undefined;

  return {
    id: req.id,
    key,
    waitsOnReader:
      req.status === "pending" &&
      !!ctx.reader &&
      req.waits_on?.id === ctx.reader,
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
    notMe,
    notMeHold,
    outcome,
    receipt,
    notice,
    staleDecisionText,
    readOnlyHint,
    ...(knowledgeProposal &&
    req.proposals.length === 0 &&
    words &&
    "erased_at" in words &&
    typeof words.erased_at === "string"
      ? { erasedKnowledge: true as const }
      : {}),
    knowledge,
    writeTarget: {
      namespace: ctx.namespaceId,
      space: req.space?.id,
      request: req.id,
    },
  };
}
