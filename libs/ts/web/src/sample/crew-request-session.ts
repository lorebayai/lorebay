import type { RosterPerson } from "../views/spaces/spaces/members/members-model";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import {
  decisionFor,
  type Decisions,
} from "../views/spaces/knowledge/review/review-model";
import { world } from "@lorebay/ui/story-data";
import { requests } from "./inbox";
import { reviewFixture } from "./knowledge";
import type { RequestAssignment } from "./request-assignment";
import { requiredFixture } from "./required-fixture";
import {
  contentWritable,
  framePerson,
  initialMemberState,
  spaceLead,
  type MemberSession,
  type SpaceAccess,
} from "./space-access";

const paymentId = "R-33";
const reviewId = "R-34";
const requestIds = [paymentId, reviewId] as const;
type CrewRequestId = (typeof requestIds)[number];

type Transfer = {
  id: string;
  name: string;
  from: string;
  reason: string;
  assignment?: RequestAssignment;
};
type RecordedDecision = { actor: string; at: string; channel: "web" };
type PaymentDecision = RecordedDecision & {
  actorId?: string;
  verb: "Approved" | "Declined";
  reason?: string;
};

export interface CrewRequestState {
  transfers: Partial<Record<CrewRequestId, Transfer>>;
  payment?: PaymentDecision;
  paymentWithdrawal?: string;
  review?: Decisions;
  reviewSettlement?: RecordedDecision;
  reviewWithdrawal?: string;
  reviewWithdrawals?: Readonly<Partial<Record<string, string>>>;
}

const crewReview = requiredFixture(
  reviewFixture("focused").queue.find(({ id }) => id === reviewId),
  "Crew plan limits review",
);

function reviewOpen(
  decisions: Decisions,
  withdrawals?: CrewRequestState["reviewWithdrawals"],
) {
  return crewReview.changes.some(
    (change) => !withdrawals?.[change.id] && !decisionFor(change, decisions),
  );
}

const baseRequests = requestIds.map((id) => ({
  id,
  request: requiredFixture(
    requests.find((request) => request.id === id),
    id,
  ),
}));

export function crewRequestRows(state?: CrewRequestState) {
  return baseRequests.map(({ id, request }) => {
    const transfer = state?.transfers[id];
    return {
      id,
      recordId: request.id === paymentId ? request.recordId : undefined,
      title: request.question,
      asker: request.asker,
      target: request.target,
      recipient: transfer?.id ?? "elena",
      transfer,
      open:
        id === paymentId
          ? !state?.payment && !state?.paymentWithdrawal
          : reviewOpen(state?.review ?? {}, state?.reviewWithdrawals),
      withdrawal:
        id === reviewId ? state?.reviewWithdrawal : state?.paymentWithdrawal,
      leadOnly: id === reviewId,
    };
  });
}

export function withdrawCrewReview(
  state: CrewRequestState,
  reason: string,
  affected?: readonly string[],
) {
  const review = state.review ?? {};
  const changed = crewReview.changes.filter(
    (change) =>
      (!affected || affected.includes(change.id)) &&
      !state.reviewWithdrawals?.[change.id] &&
      !decisionFor(change, review),
  );
  if (!changed.length) return state;
  const reviewWithdrawals = {
    ...state.reviewWithdrawals,
    ...Object.fromEntries(changed.map(({ id }) => [id, reason])),
  };
  return {
    ...state,
    reviewWithdrawals,
    reviewWithdrawal: reviewOpen(review, reviewWithdrawals)
      ? undefined
      : reason,
  };
}

export function knowledgeAskerKey(agent: string, sponsor: string) {
  return agent + "\u0000" + sponsor;
}

export function withdrawCrewAgentReview(
  state: CrewRequestState,
  agents: ReadonlySet<string>,
  reason: string,
) {
  const asker = baseRequests.find(({ id }) => id === reviewId)?.request.asker;
  return asker && agents.has(asker) ? withdrawCrewReview(state, reason) : state;
}

export function seniorCrewOwner(rows: readonly RosterPerson[], except: string) {
  return rows
    .filter(({ id, left, role }) => id !== except && !left && role === "Owner")
    .sort(
      (a, b) => Date.parse(`${a.joined} 2026`) - Date.parse(`${b.joined} 2026`),
    )[0];
}

export function passOpenCrewRequests(
  state: CrewRequestState,
  departing: RosterPerson,
  reason: string,
  receive: (
    request: ReturnType<typeof crewRequestRows>[number],
  ) => RosterPerson | undefined,
): CrewRequestState {
  const transfers = { ...state.transfers };
  for (const request of crewRequestRows(state)) {
    if (!request.open || request.recipient !== departing.id) continue;
    const receiver = receive(request);
    if (
      !receiver ||
      receiver.id === departing.id ||
      receiver.left ||
      receiver.role === "Viewer" ||
      (request.leadOnly &&
        receiver.role !== "Owner" &&
        receiver.role !== "Admin")
    )
      continue;
    transfers[request.id] = {
      id: receiver.id,
      name: receiver.name,
      from: departing.name,
      reason,
    };
  }
  return { ...state, transfers };
}

export function crewRequestDelta(id: string, state?: CrewRequestState) {
  return (
    crewRequestRows(state).filter(
      (request) => request.open && request.recipient === id,
    ).length - (id === "elena" ? requestIds.length : 0)
  );
}

export function goalWithCrewPayment(
  goal: GoalListGoal,
  access: SpaceAccess,
  state?: CrewRequestState,
) {
  if (
    goal.request?.id !== paymentId ||
    (!state?.payment &&
      !state?.paymentWithdrawal &&
      !state?.transfers[paymentId])
  )
    return goal;
  if (state.payment || state.paymentWithdrawal)
    return { ...goal, request: undefined };
  const transfer = requiredFixture(state.transfers[paymentId], paymentId);
  return {
    ...goal,
    request: {
      ...goal.request,
      decider: transfer.name,
      approval: goal.request.approval && {
        ...goal.request.approval,
        assignedTo: transfer.name,
        assignedToId: transfer.id,
      },
      mayDecide: transfer.id === access.id && contentWritable(access),
    },
  };
}

export function recordCrewPayment(
  session: MemberSession,
  access: SpaceAccess,
  verb: string,
  reason?: string,
) {
  if ((verb !== "Approved" && verb !== "Declined") || !contentWritable(access))
    return false;
  const at = new Date().toISOString();
  return session.update((prior) => {
    const current = prior ?? initialMemberState("menu-members", access);
    const crew = current.crewRequests;
    const actor = current.rows.find(
      ({ id, left }) => id === access.id && !left,
    );
    if (
      !actor ||
      actor.role === "Viewer" ||
      crew.payment ||
      crew.paymentWithdrawal ||
      (crew.transfers[paymentId]?.id ?? "elena") !== actor.id
    )
      return prior;
    return {
      ...current,
      crewRequests: {
        ...crew,
        payment: {
          verb,
          actor: actor.name,
          actorId: actor.id,
          at,
          channel: "web",
          reason,
        },
      },
    };
  });
}

export function recordCrewReview(
  session: MemberSession,
  access: SpaceAccess,
  result: Decisions,
) {
  if (!contentWritable(access) || !spaceLead(access)) return;
  const at = new Date().toISOString();
  session.update((prior) => {
    const current = prior ?? initialMemberState("menu-members", access);
    const actor = current.rows.find(
      ({ id, left }) => id === access.id && !left,
    );
    if (!actor || (actor.role !== "Owner" && actor.role !== "Admin"))
      return prior;
    const crew = current.crewRequests;
    if (crew.reviewWithdrawal) return prior;
    const review = { ...crew.review };
    for (const change of crewReview.changes) {
      const decided = decisionFor(change, result);
      if (
        decided &&
        !crew.reviewWithdrawals?.[change.id] &&
        !change.stale &&
        !decisionFor(change, review)
      )
        review[change.id] = {
          ...decided,
          recordedBy: {
            reviewer: {
              kind: "person",
              name: actor.name,
              initials: framePerson(actor.id)?.initial ?? world.me.initial,
            },
            at,
          },
        };
    }
    const reviewSettlement =
      crew.reviewSettlement ??
      (!reviewOpen(review, crew.reviewWithdrawals)
        ? {
            actor: actor.name,
            at,
            channel: "web" as const,
          }
        : undefined);
    return { ...current, crewRequests: { ...crew, review, reviewSettlement } };
  });
}
