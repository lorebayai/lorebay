"use client";
import { routePath } from "../routes";

import type {
  RosterPerson,
  SpaceRole,
} from "../views/spaces/spaces/members/members-model";
import type {
  AnswerRecord,
  SponsorQuestion,
} from "../views/spaces/tasks/task-page/use-task";
import type { Request } from "../views/spaces/requests/request";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import { statusWord } from "../views/spaces/tasks/tasks-list/task-appearance";
import { agent, member, person } from "@lorebay/ui/story-data";
import { useCallback, useRef, useState } from "react";
import { storyRequestRecordKey } from "./story-records";
import type { CrewRequestState } from "./crew-request-session";
import { assignmentWords, type RequestAssignment } from "./request-assignment";
import {
  defaultOrgId,
  goalRecordChanges,
  useLinkedGoalFindings,
  type SavedGoalTerms,
} from "./goal-findings";
import { rosterFixtures } from "./space-members";
import {
  askForTaskReview,
  cancellationAge,
  sponsorQuestionId,
  sponsorTaskQuestion,
  taskReviewWasWithdrawn,
  crewRuleSupportTask,
  listTaskFixtures,
  pendingTaskRequests,
  recordAnswer,
  taskRequestKey,
  taskReviewRequestId,
  taskWithRecordedVerdict,
  withdrawTaskReview,
  type TaskResultHistory,
} from "./space-tasks";

export type SpaceAccess = {
  id: string;
  role: SpaceRole;
  organizationCeiling?: "Viewer";
  availability: "ready" | "offline" | "read-only";
};

export type MemberAnswer = AnswerRecord & {
  actorId: string;
  actorName: string;
  pickedAt?: number;
  settledAt?: number;
  replacedPick?: boolean;
};

type TaskQuestion = Pick<
  NonNullable<Task["requests"]>[number],
  "id" | "recordId"
>;

export function memberTaskAnswerKey(
  task: Pick<Task, "recordId" | "spaceId">,
  question: TaskQuestion,
) {
  if (task.recordId && question.recordId)
    return storyRequestRecordKey(
      task.spaceId,
      task.recordId,
      question.recordId,
    );
}

export function memberAnswerForTask(
  state: Pick<MemberState, "answers"> | undefined,
  task: Pick<Task, "id" | "recordId" | "spaceId">,
  question: TaskQuestion,
) {
  const key = memberTaskAnswerKey(task, question);
  const answer = key ? state?.answers[key] : undefined;
  return (
    answer && {
      ...answer,
      id: question.id,
      taskId: task.id,
      spaceId: task.spaceId,
    }
  );
}

type AnswerRequest = Pick<Request, "target" | "recordId">;

export function memberRequestAnswerKey(request: AnswerRequest) {
  const { target, recordId } = request;
  if (target.objectId && recordId)
    return storyRequestRecordKey(target.spaceId, target.objectId, recordId);
}

export function memberAnswerForRequest(
  state: Pick<MemberState, "answers"> | undefined,
  request: AnswerRequest,
) {
  const key = memberRequestAnswerKey(request);
  return key ? state?.answers[key] : undefined;
}

function mayRecordAnswer(
  state: MemberState,
  key: string,
  address: string,
  actor: string,
) {
  const assigned =
    state.passedRequests[address] ?? state.goalRequestTransfers[address];
  return (
    !state.departedTasks[key] &&
    !state.withdrawnTaskRequests[address] &&
    !state.withdrawnGoalRequests[address] &&
    (!assigned || assigned.id === actor) &&
    state.rows.some(
      (row) => row.id === actor && row.role !== "Viewer" && !row.left,
    )
  );
}

export type TaskWorkChange =
  | { kind: "cancel"; reason: string; at: number }
  | { kind: "review"; reviewer: string; version: number }
  | ({ kind: "question" } & SponsorQuestion);

type TaskWork = {
  taskRecordId?: string;
  cancellation?: { by: string; reason: string; at: number };
  assignment?: { by: string; reviewer: string; version: number; at: number };
  questions?: readonly (SponsorQuestion & {
    id: string;
    by: string;
    recipient: string;
    recipientId: string;
    at: number;
  })[];
};

type GoalOwnership = { lead: string; offeredTo?: string; recordId?: string };

export interface MemberState {
  taskWork?: Readonly<Partial<Record<string, TaskWork>>>;
  spaceId?: string;
  rows: RosterPerson[];
  changedRoles?: ReadonlySet<string>;
  pendingGoals: Readonly<Record<string, GoalOwnership>>;
  releasedPursuits: Readonly<Record<string, { agent: string; reason: string }>>;
  goalRecords?: readonly GoalListGoal[];
  goalTerms?: ReadonlyMap<string, SavedGoalTerms>;
  goalWorkSources?: Readonly<Partial<Record<string, readonly Task[]>>>;
  nextGoalAchievement?: number;
  goalRequestTransfers: Readonly<
    Record<
      string,
      {
        id: string;
        name: string;
        reason: string;
        assignment?: RequestAssignment;
      }
    >
  >;
  withdrawnGoalRequests: Readonly<Record<string, string>>;
  passedRequests: Readonly<
    Record<
      string,
      {
        taskKey: string;
        id: string;
        name: string;
        reason: string;
        assignment?: RequestAssignment;
      }
    >
  >;
  previousRequestRecipients?: Readonly<Record<string, readonly string[]>>;
  departedTasks: Readonly<
    Record<
      string,
      { task: Task; status: "canceled" | "planned"; reason: string; at: number }
    >
  >;
  withdrawnTaskRequests: Readonly<Record<string, string>>;
  retiredKnowledgeAskers: Readonly<Record<string, string>>;
  answers: Readonly<Record<string, MemberAnswer | undefined>>;
  results: TaskResultHistory;
  crewRequests: CrewRequestState;
}

export function initialMemberState(
  state: string,
  access?: SpaceAccess,
  spaceId = "crew",
): MemberState {
  const rows = rosterFixtures(state, spaceId);
  if (access) {
    const index = rows.findIndex(({ id }) => id === access.id);
    const row = rows[index];
    const actor = member(access.id);
    if (row) rows[index] = { ...row, role: access.role, left: undefined };
    else if (actor && spaceId === "crew")
      rows.push({
        id: actor.id,
        name: actor.name,
        joined: actor.joined,
        role: access.role,
        tasks: [],
        agents: [],
      });
  }
  return {
    spaceId,
    rows,
    pendingGoals:
      state === "ownership-recipient"
        ? { "G-4": { lead: "elena", offeredTo: "priya" } }
        : {},
    passedRequests: {},
    departedTasks: {},
    releasedPursuits: {},
    withdrawnTaskRequests: {},
    retiredKnowledgeAskers: {},
    goalRequestTransfers: {},
    withdrawnGoalRequests: {},
    answers: {},
    results: {},
    crewRequests: { transfers: {} },
  };
}

export function useMemberSession(
  initial?: () => MemberState | undefined,
  orgId = defaultOrgId,
) {
  const [state, setState] = useState<MemberState | undefined>(initial);
  const latest = useRef(state);
  const findings = useLinkedGoalFindings(orgId);

  const read = useCallback(() => latest.current, []);
  const update = useCallback(
    (change: (current: MemberState | undefined) => MemberState | undefined) => {
      const current = latest.current;
      const next = change(current);
      if (next === current) return false;
      latest.current = next;
      setState(next);
      return true;
    },
    [],
  );

  return { state, read, update, findings };
}

export type MemberSession = ReturnType<typeof useMemberSession>;

type GoalWorkChange = { task: Task; label: string };
type GoalWithWorkChanges = GoalListGoal & {
  workTaskChanges?: Readonly<Partial<Record<string, GoalWorkChange>>>;
};

export function goalWorkTaskChanges(goal: GoalListGoal) {
  return (goal as GoalWithWorkChanges).workTaskChanges;
}

function goalWorkAfterTaskDepartures(goal: GoalListGoal, state: MemberState) {
  const captured = state.goalWorkSources?.[goal.href];
  if (!captured && !goal.workSummary) return undefined;
  const byKey = new Map(
    (
      captured ??
      listTaskFixtures("default").filter((task) => task.goal === goal.key)
    ).map((task) => [task.key, task]),
  );
  for (const { task } of Object.values(state.departedTasks)) {
    if (task.goal === goal.key && !byKey.has(task.key))
      byKey.set(task.key, task);
  }
  const changed = (task: Task) =>
    Boolean(state.departedTasks[task.key]) ||
    Boolean(
      task.href &&
      task.version !== undefined &&
      state.results[task.href]?.[task.version]?.decision,
    ) ||
    pendingTaskRequests(task).some((request) => {
      const key = taskRequestKey(task, request.id);
      const answer = memberAnswerForTask(state, task, request);
      return (
        state.withdrawnTaskRequests[key] ||
        state.passedRequests[key] ||
        (answer && answer.due === undefined)
      );
    });
  if (
    !captured &&
    goal.key === crewRuleSupportTask.goal &&
    !byKey.has(crewRuleSupportTask.key) &&
    changed(crewRuleSupportTask)
  )
    byKey.set(crewRuleSupportTask.key, crewRuleSupportTask);
  const sources = [...byKey.values()];
  const affected = new Set(sources.filter(changed).map(({ key }) => key));
  if (!affected.size) return undefined;
  const authority = {
    name: goal.owner,
    role: "Viewer" as const,
    writable: false,
  };
  const tasks = sources.map((task) =>
    taskAfterMemberChange(
      taskAfterAnswers(
        taskWithRecordedVerdict(task, state.results, authority),
        state,
      ),
      state,
    ),
  );
  const groups = [
    ["waiting", "waiting"],
    ["review", "to review"],
    ["failed", "failed"],
    ["returned", "returned"],
    ["quiet", "quiet"],
    ["working", "working"],
    ["planned", "planned"],
    ["done", "done"],
    ["canceled", "canceled"],
  ] as const;
  const workSummary = groups
    .flatMap(([group, label]) => {
      const count = tasks.filter(
        (task) => (task.status === "quiet" ? "quiet" : task.group) === group,
      ).length;
      return count ? [`${String(count)} ${label}`] : [];
    })
    .join(" · ");
  const open = new Map(
    tasks.flatMap((task) =>
      pendingTaskRequests(task).map(({ id }) => [id, task] as const),
    ),
  );
  return {
    workTaskChanges: Object.fromEntries(
      tasks.flatMap((task) =>
        task.href && affected.has(task.key)
          ? [[task.href, { task, label: statusWord(task) }]]
          : [],
      ),
    ),
    workSummary,
    workQuestions: goal.workQuestions?.flatMap((question) => {
      const task = open.get(question.id);
      if (!task) return [];
      const transfer = state.passedRequests[taskRequestKey(task, question.id)];
      return [
        transfer
          ? {
              ...question,
              about: [task.title, transfer.name, task.age]
                .filter(Boolean)
                .join(" · "),
            }
          : question,
      ];
    }),
    workResults: goal.workResults?.map((result) => {
      const task = tasks.find(({ key }) => key === result.id);
      return task ? { ...result, about: statusWord(task) } : result;
    }),
  };
}

const goalRequestLabels = {
  approval: "Approval request",
  blocked: "Blocked goal request",
  change: "Change request",
  confirm: "Confirmation request",
  offer: "Ownership offer",
  proposal: "Proposal request",
} as const;

function goalRequestCaption(
  goal: GoalListGoal,
  withdrawn: string | undefined,
  recipient: string | undefined,
  reader?: string,
) {
  const request = goal.request;
  if (!request || (!withdrawn && !recipient)) return undefined;
  if (
    goal.checks.some(({ state }) => state === "failed") &&
    goal.healthWithoutFailedChecks &&
    goal.reason !== goal.healthWithoutFailedChecks.reason
  )
    return goal.reason;
  const label = goalRequestLabels[request.kind];
  if (withdrawn) {
    const closed = `${label} withdrawn · ${withdrawn}`;
    if (request.kind !== "proposal") return closed;
    const sponsor = agent(request.asker)?.sponsor;
    const author = sponsor ? `${request.asker} for ${sponsor}` : request.asker;
    return `Proposed by ${author} · ${closed}`;
  }
  if (!recipient) return undefined;
  if (request.kind === "confirm") {
    const total = goal.checks.length;
    const passed = goal.checks.filter(({ state }) => state === "passed").length;
    const claimed = goal.checks.filter(
      ({ state }) => state === "claimed",
    ).length;
    const checks =
      passed === total
        ? `All ${String(total)} checks pass`
        : claimed > 0
          ? `${String(passed)} of ${String(total)} checks pass · ${String(claimed)} to review`
          : `${String(passed)} of ${String(total)} checks pass`;
    return `${checks} · ${recipient === reader ? "confirm it’s achieved" : `waiting for ${recipient} to confirm`}`;
  }
  return `${label} · waiting on ${recipient}`;
}

export function goalAfterMemberChange(
  goal: GoalListGoal,
  state?: MemberState,
  reader?: string,
  readerId?: string,
): GoalListGoal {
  if (!state) return goal;
  const ownership = state.pendingGoals[goal.key];
  const owner = state.rows.find(
    ({ id, left }) => id === (ownership?.lead ?? goal.ownerId) && !left,
  );
  const ownerChanged =
    owner && (owner.id !== goal.ownerId || owner.name !== goal.owner);
  const released = state.releasedPursuits[goal.key];
  const lostAgent =
    !goal.finished && released && released.agent === goal.agent?.name;
  const requestKey =
    goal.request &&
    (goal.request.recordId
      ? storyRequestRecordKey(goal.spaceId, goal.id, goal.request.recordId)
      : `${goal.key}:${goal.request.id}`);
  const transfer = requestKey
    ? state.goalRequestTransfers[requestKey]
    : undefined;
  const withdrawn = requestKey
    ? state.withdrawnGoalRequests[requestKey]
    : undefined;
  const work = goalWorkAfterTaskDepartures(goal, state);
  if (!ownerChanged && !lostAgent && !transfer && !withdrawn && !work)
    return goal;
  const confirmation = goal.request?.kind === "confirm" && owner;
  const recipient = confirmation || transfer;
  return {
    ...goal,
    ...work,
    owner: owner?.name ?? goal.owner,
    ownerId: owner?.id ?? goal.ownerId,
    reason:
      goalRequestCaption(goal, withdrawn, recipient?.name, reader) ??
      (lostAgent ? released.reason : goal.reason),
    ...(lostAgent && { agent: undefined }),
    ...(goal.request &&
      recipient && {
        request: {
          ...goal.request,
          decider: recipient.name,
          deciderId: recipient.id,
          mayDecide:
            goal.mayCheck &&
            (readerId ? recipient.id === readerId : recipient.name === reader),
          terms: transfer
            ? [
                goal.request.terms,
                `Passed to ${transfer.name} · ${transfer.reason}`,
              ]
                .filter(Boolean)
                .join(" · ")
            : goal.request.terms,
        },
      }),
    ...(withdrawn && { request: undefined }),
  };
}

export function offerGoalOwnership(
  session: MemberSession,
  access: SpaceAccess,
  goal: GoalListGoal,
  recipientId: string,
) {
  if (!contentWritable(access) || goal.finished || goal.health === "Proposed")
    return;
  const space = goal.href.split("/")[2];
  if (!space) return;
  session.update(
    (prior = initialMemberState("menu-members", access, space)) => {
      if (prior.spaceId !== space) return prior;
      const actor = prior.rows.find(
        ({ id, role, left }) => id === access.id && role !== "Viewer" && !left,
      );
      const recipient = prior.rows.find(
        ({ id, role, left }) =>
          id === recipientId && role !== "Viewer" && !left,
      );
      const known = prior.pendingGoals[goal.key];
      if (
        !actor ||
        !recipient ||
        actor.id === recipient.id ||
        known?.offeredTo ||
        goal.request?.kind === "offer" ||
        (known?.lead ?? goal.ownerId) !== actor.id
      )
        return prior;
      return {
        ...prior,
        pendingGoals: {
          ...prior.pendingGoals,
          [goal.key]: { lead: actor.id, offeredTo: recipient.id },
        },
      };
    },
  );
}

export function goalOwnershipCandidates(
  session: MemberSession,
  access: SpaceAccess,
) {
  return (session.state?.rows ?? rosterFixtures("menu-members"))
    .filter(
      ({ id, left, role }) => id !== access.id && !left && role !== "Viewer",
    )
    .map(({ id, name }) => ({ id, name }));
}

export function recordGoalMembershipEffects(
  session: MemberSession,
  access: SpaceAccess,
  before: GoalListGoal,
  after: GoalListGoal,
  tasks?: readonly Task[],
) {
  if (
    before === after ||
    !contentWritable(access) ||
    !before.href.startsWith(
      routePath("goals", {
        namespace: "rowanfield",
        space: session.state?.spaceId ?? "crew",
      }) + "/",
    )
  )
    return;
  const closed = !before.finished && Boolean(after.finished);
  const dropped = closed && after.finished === "Dropped";
  const at = dropped ? Date.now() : undefined;
  const changes = goalRecordChanges(before, after);
  session.update((prior) => {
    const current =
      prior ??
      initialMemberState("menu-members", access, before.href.split("/")[2]);
    const actor = current.rows.find(
      ({ id, role, left }) => id === access.id && role !== "Viewer" && !left,
    );
    const pending = current.pendingGoals[before.key];
    if (
      !actor ||
      actor.id !== before.ownerId ||
      (pending && pending.lead !== actor.id)
    )
      return prior;
    const paymentEnds =
      closed &&
      before.request?.id === "R-33" &&
      !current.crewRequests.payment &&
      !current.crewRequests.paymentWithdrawal;
    const departedTasks = { ...current.departedTasks };
    let goalWorkSources = current.goalWorkSources;
    if (at !== undefined) {
      const previous = goalWorkSources?.[before.href];
      const currentTasks =
        tasks?.filter(({ goal }) => goal === before.key) ??
        previous ??
        listTaskFixtures("default").filter(({ goal }) => goal === before.key);
      for (const source of currentTasks) {
        const task = taskAfterMemberChange(source, current);
        if (task.status === "planned" && task.group === "planned")
          departedTasks[task.key] = {
            task,
            status: "canceled",
            reason: `not needed: ${before.key} was dropped by ${actor.name}`,
            at,
          };
      }
      const knownTasks = new Set(currentTasks.map(({ key }) => key));
      const linkedWork = Object.values(
        goalWorkTaskChanges(before) ?? {},
      ).flatMap((change) =>
        change &&
        !knownTasks.has(change.task.key) &&
        !departedTasks[change.task.key]
          ? [change.task]
          : [],
      );
      goalWorkSources = {
        ...goalWorkSources,
        [before.href]: [...currentTasks, ...linkedWork],
      };
    }
    return {
      ...current,
      departedTasks,
      goalWorkSources,
      releasedPursuits:
        closed && before.agent
          ? {
              ...current.releasedPursuits,
              [before.key]: { agent: before.agent.name, reason: after.reason },
            }
          : current.releasedPursuits,
      goalRecords: current.goalRecords?.map((goal) =>
        goal.id === before.id ? { ...goal, ...changes } : goal,
      ),
      pendingGoals:
        closed && pending?.offeredTo
          ? { ...current.pendingGoals, [before.key]: { lead: pending.lead } }
          : current.pendingGoals,
      crewRequests: paymentEnds
        ? { ...current.crewRequests, paymentWithdrawal: after.reason }
        : current.crewRequests,
    };
  });
}

export function settleGoalOwnership(
  session: MemberSession,
  access: SpaceAccess,
  goal: GoalListGoal,
  offer: GoalOwnership,
  accept: boolean,
) {
  if (
    goal.finished ||
    offer.offeredTo !== access.id ||
    !contentWritable(access)
  )
    return false;
  return session.update((current) => {
    const actual = current?.pendingGoals[goal.key];
    if (
      !current ||
      current.spaceId !== goal.spaceId ||
      actual?.lead !== offer.lead ||
      actual.offeredTo !== access.id ||
      actual.recordId !== offer.recordId ||
      !current.rows.some(({ id, left }) => id === offer.lead && !left) ||
      !current.rows.some(
        ({ id, role, left }) => id === access.id && role !== "Viewer" && !left,
      )
    )
      return current;
    return {
      ...current,
      pendingGoals: {
        ...current.pendingGoals,
        [goal.key]: { lead: accept ? access.id : offer.lead },
      },
    };
  });
}

export function goalOwnershipOffer(
  session: MemberSession,
  access: SpaceAccess,
  goal: GoalListGoal,
) {
  const pending = session.state?.pendingGoals[goal.key];
  if (!pending?.offeredTo || goal.finished) return undefined;
  const offering = session.state?.rows.find(
    ({ id, left }) => id === pending.lead && !left,
  );
  const recipient = session.state?.rows.find(
    ({ id, role, left }) =>
      id === pending.offeredTo && role !== "Viewer" && !left,
  );
  if (!offering || !recipient) return undefined;
  return {
    offering: offering.name,
    recipient: recipient.name,
    onAccept:
      access.id === recipient.id && contentWritable(access)
        ? () => settleGoalOwnership(session, access, goal, pending, true)
        : undefined,
  };
}

function elapsedMinutes(at: number) {
  return Math.max(0, Math.floor((Date.now() - at) / 60_000));
}

export function taskWithCurrentWork(source: Task, state?: MemberState): Task {
  let task = source;
  const work = task.href && state?.taskWork?.[task.href];
  if (!work || work.taskRecordId !== task.recordId) return task;
  if (work.questions?.length) {
    task = {
      ...task,
      requests: [
        ...(task.requests ?? []).filter(
          (item) => !sponsorTaskQuestion(item.id),
        ),
        ...work.questions.map((question, index) => ({
          id: sponsorQuestionId(task, index),
          recordId: question.id,
          version: 1,
          answererId: question.recipientId,
          taskId: task.id,
          spaceId: task.spaceId,
          kind: "answer" as const,
          who: question.by,
          verb: "asks",
          age: `${String(elapsedMinutes(question.at))} min`,
          title: question.words,
          short: question.words,
          act: "Answer",
          answerer: question.recipient,
        })),
      ],
    };
  }
  if (
    work.cancellation &&
    (task.status === "quiet" || task.canceledAt === work.cancellation.at)
  ) {
    const { by, reason, at } = work.cancellation;
    return {
      ...task,
      group: "canceled",
      status: "canceled",
      reason: `Canceled by ${by}`,
      canceledBy: by,
      canceledReason: reason,
      canceledAt: at,
      ...cancellationAge(at),
    };
  }
  const ask = work.assignment;
  return ask &&
    !taskReviewWasWithdrawn(task) &&
    task.status === "delivered" &&
    task.version === ask.version
    ? askForTaskReview(
        {
          ...task,
          age: `${String(elapsedMinutes(ask.at))} min`,
          minutes: elapsedMinutes(ask.at),
        },
        ask.reviewer,
        ask.by,
      )
    : task;
}

export function taskReviewers(
  space: string,
  reader: string,
  state?: MemberState,
) {
  const rows = state?.rows ?? rosterFixtures("default", space);
  return rows
    .filter(
      (person) =>
        !person.left && person.role !== "Viewer" && person.name !== reader,
    )
    .map((person) => person.name);
}

export function changeTaskWork(
  session: MemberSession,
  access: SpaceAccess,
  source: Task,
  change: TaskWorkChange,
) {
  const href = source.href;
  const space = href?.split("/")[2];
  if (!href || !space || !contentWritable(access)) return;
  const at = Date.now();
  session.update((previous) => {
    const state = previous ?? initialMemberState("default", access, space);
    const reader = state.rows.find(({ id, left }) => id === access.id && !left);
    if (!reader || reader.role === "Viewer" || state.spaceId !== space)
      return previous;
    const current = taskWithRecordedVerdict(
      taskAfterMemberChange(source, state),
      state.results,
      { name: reader.name, role: reader.role, writable: true },
    );
    const saved = state.taskWork?.[href];
    const work =
      saved && saved.taskRecordId === source.recordId
        ? saved
        : { taskRecordId: source.recordId };
    let next: TaskWork;
    if (change.kind === "cancel") {
      if (
        !change.reason.trim() ||
        current.status !== "quiet" ||
        (current.sponsor !== reader.name &&
          reader.role !== "Owner" &&
          reader.role !== "Admin")
      )
        return previous;
      next = {
        ...work,
        cancellation: {
          by: reader.name,
          reason: change.reason.trim(),
          at: change.at,
        },
      };
    } else if (change.kind === "review") {
      if (
        current.status !== "delivered" ||
        current.sponsor !== reader.name ||
        current.version !== change.version ||
        !taskReviewers(space, reader.name, state).includes(change.reviewer)
      )
        return previous;
      next = {
        ...work,
        assignment: {
          by: reader.name,
          reviewer: change.reviewer,
          at,
          version: change.version,
        },
      };
    } else {
      const sponsor = state.rows.find(
        ({ name, role, left }) =>
          name === current.sponsor && !left && role !== "Viewer",
      );
      if (
        !change.words.trim() ||
        !sponsor ||
        sponsor.id === reader.id ||
        work.questions?.some(
          (question) =>
            question.by === reader.name &&
            question.recipient === current.sponsor &&
            question.topic === change.topic &&
            question.words === change.words.trim(),
        ) ||
        (change.topic === "retry" && current.status !== "failed") ||
        (change.topic === "stop" && current.status !== "working")
      )
        return previous;
      next = {
        ...work,
        questions: [
          ...(work.questions ?? []),
          {
            id: crypto.randomUUID(),
            topic: change.topic,
            words: change.words.trim(),
            by: reader.name,
            recipient: sponsor.name,
            recipientId: sponsor.id,
            at,
          },
        ],
      };
    }
    return { ...state, taskWork: { ...state.taskWork, [href]: next } };
  });
}

export function taskAfterMemberChange(source: Task, state?: MemberState): Task {
  const task = taskWithCurrentWork(source, state);
  const departure = state?.departedTasks[task.key];
  if (departure) {
    const canceled = departure.status === "canceled";
    return {
      ...task,
      group: departure.status,
      status: departure.status,
      reason: departure.reason,
      waiter: undefined,
      ask: undefined,
      passedOn: undefined,
      ...(canceled
        ? cancellationAge(departure.at)
        : { age: "Just now", minutes: 0 }),
      ...(!canceled && {
        agent: "",
        agentInfo: undefined,
        checkpoint: undefined,
      }),
      canceledBy: canceled ? "Lorebay" : undefined,
      canceledReason: canceled ? departure.reason : undefined,
      canceledAt: canceled ? departure.at : undefined,
    };
  }

  const requests = pendingTaskRequests(task);
  const open = requests[0];
  const request = open && state?.passedRequests[taskRequestKey(task, open.id)];
  if (task.group === "review")
    return open && state?.withdrawnTaskRequests[taskRequestKey(task, open.id)]
      ? withdrawTaskReview(task)
      : request
        ? {
            ...task,
            waiter: request.name,
            passedOn: request.assignment ? undefined : request.reason,
            requestAssignment:
              request.assignment && assignmentWords(request.assignment),
          }
        : task;
  if (task.group === "done" || task.group === "returned") {
    const previous =
      state?.passedRequests[taskRequestKey(task, taskReviewRequestId(task))];
    return previous ? { ...task, passedOn: previous.reason } : task;
  }
  const questions = task.requests
    ?.filter((item) => {
      if (state?.withdrawnTaskRequests[taskRequestKey(task, item.id)])
        return false;
      const answered = memberAnswerForTask(state, task, item);
      return (
        !sponsorTaskQuestion(item.id) || !answered || answered.due !== undefined
      );
    })
    .map((item) => {
      const passed = state?.passedRequests[taskRequestKey(task, item.id)];
      return passed
        ? { ...item, answerer: passed.name, answererId: passed.id }
        : item;
    });
  return questions
    ? {
        ...task,
        waiter: request?.name ?? task.waiter,
        waiterId: request?.id ?? task.waiterId,
        passedOn: request?.assignment
          ? undefined
          : (request?.reason ?? task.passedOn),
        requestAssignment:
          request?.assignment && assignmentWords(request.assignment),
        requests: questions,
      }
    : task;
}

export function taskWaitingDelta(
  before: readonly Task[],
  after: readonly Task[],
  reader: string,
) {
  const count = (tasks: readonly Task[]) =>
    tasks
      .flatMap(pendingTaskRequests)
      .filter(({ answerer }) => answerer === reader).length;
  return count(after) - count(before);
}

export function taskAfterAnswers(task: Task, state?: MemberState): Task {
  return pendingTaskRequests(task).reduce((current, request) => {
    const answer = memberAnswerForTask(state, task, request);
    return answer && answer.due === undefined
      ? recordAnswer(current, request.id)
      : current;
  }, task);
}

export function changeMemberAnswer(
  session: MemberSession,
  target: Task | Request,
  requestId: string,
  access: SpaceAccess,
  answer: AnswerRecord | null,
  initial?: MemberState,
  binding?: Request,
) {
  if (
    !contentWritable(access) ||
    (answer && (answer.id !== requestId || !answer.words.trim()))
  )
    return false;
  const key =
    "key" in target
      ? target.key
      : (target.target.objectKey ?? target.target.href);
  if (!key) return false;
  const spaceId = "key" in target ? target.spaceId : target.target.spaceId;
  const taskRequest =
    "key" in target
      ? target.requests?.find((item) =>
          binding?.recordId
            ? item.recordId === binding.recordId
            : item.id === requestId,
        )
      : undefined;
  const targetId = "key" in target ? target.recordId : target.target.objectId;
  const requestRecordId =
    "key" in target ? taskRequest?.recordId : target.recordId;
  if (
    !targetId ||
    !requestRecordId ||
    (binding &&
      (binding.target.objectId !== targetId ||
        binding.target.spaceId !== spaceId ||
        binding.recordId !== requestRecordId))
  )
    return false;
  const storeAt = storyRequestRecordKey(spaceId, targetId, requestRecordId);
  const at = Date.now();
  const undoing = (session.read() ?? initial)?.answers[storeAt];
  const changed = session.update((prior) => {
    const current =
      prior ?? initial ?? initialMemberState("menu-members", access);
    const reader = current.rows.find(
      ({ id, left }) => id === access.id && !left,
    );
    if (!reader || !mayRecordAnswer(current, key, storeAt, reader.id))
      return prior;
    if ("key" in target) {
      const request = pendingTaskRequests(
        taskAfterMemberChange(target, current),
      ).find((item) => item.recordId === requestRecordId);
      if (
        !request ||
        (answer &&
          (request.answererId
            ? request.answererId !== reader.id
            : request.answerer !== reader.name))
      )
        return prior;
    } else if (
      (target.targetRequestId ?? target.id) !== requestId ||
      target.kind !== "Question"
    )
      return prior;
    const previous = current.answers[storeAt];
    if (previous && (previous.due === undefined || previous.due <= at))
      return prior;
    if (
      answer
        ? previous && answer.due !== undefined
        : previous !== undoing || previous?.actorId !== reader.id
    )
      return prior;
    return {
      ...current,
      answers: {
        ...current.answers,
        [storeAt]: answer
          ? {
              ...answer,
              actorId: reader.id,
              actorName: reader.name,
              pickedAt: at,
              settledAt: answer.due === undefined ? at : undefined,
              replacedPick: previous?.due !== undefined,
            }
          : undefined,
      },
    };
  });
  if (changed && answer?.due !== undefined) {
    const accepted = session.read()?.answers[storeAt];
    window.setTimeout(
      () => {
        session.update((current) =>
          current && accepted && current.answers[storeAt] === accepted
            ? {
                ...current,
                answers: {
                  ...current.answers,
                  [storeAt]: {
                    ...accepted,
                    due: undefined,
                    settledAt: Date.now(),
                  },
                },
              }
            : current,
        );
      },
      Math.max(0, answer.due - Date.now()),
    );
  }
  return changed;
}

export function taskAnswerControls(
  session: MemberSession,
  source: Task,
  active: Task,
  access: SpaceAccess,
  requestId?: string | null,
) {
  const direct =
    requestId &&
    (sponsorTaskQuestion(requestId) ||
      ((source.group === "waiting" || source.group === "working") &&
        pendingTaskRequests(source).some(({ id }) => id === requestId)))
      ? requestId
      : undefined;
  const withdrawn =
    direct &&
    session.state?.withdrawnTaskRequests[taskRequestKey(source, direct)];
  const addressed =
    direct && !session.state?.departedTasks[source.key] && !withdrawn
      ? active.requests?.find(({ id }) => id === requestId)
      : undefined;
  const request = direct
    ? addressed
    : active.group === "waiting"
      ? active.requests?.[0]
      : undefined;
  const answer = request && memberAnswerForTask(session.state, source, request);
  const answered = source.requests?.flatMap((question) => {
    const item = memberAnswerForTask(session.state, source, question);
    return item && item.due === undefined ? [item] : [];
  });
  const recorded = requestId
    ? answered?.find(({ id }) => id === requestId)
    : answered?.at(-1);
  return {
    addressed,
    record:
      answer && (answer.due === undefined || answer.actorId === access.id)
        ? answer
        : null,
    receipt:
      recorded && (active.status === "working" || direct)
        ? `Answered by ${recorded.actorName} ${recorded.channel} · ${recorded.words}`
        : withdrawn
          ? "Withdrawn · " + withdrawn
          : undefined,
    recordedFacts:
      active.status === "canceled"
        ? answered?.map((item) => ({
            id: item.id,
            label: "Recorded answer",
            value: `${item.words} · ${item.actorName} · ${item.date} · ${item.channel}`,
          }))
        : undefined,
    onChange(next: AnswerRecord | null) {
      if (request)
        changeMemberAnswer(session, source, request.id, access, next);
    },
  };
}

export function changeMemberResults(
  session: MemberSession,
  access: SpaceAccess,
  change: (results: TaskResultHistory) => TaskResultHistory,
) {
  if (!contentWritable(access)) return;
  session.update((prior) => {
    const state = prior ?? initialMemberState("menu-members", access);
    const reader = state.rows.find(({ id, left }) => id === access.id && !left);
    return reader && reader.role !== "Viewer"
      ? { ...state, results: change(state.results) }
      : prior;
  });
}

export function currentSpaceAccess(
  access: SpaceAccess,
  session?: MemberSession,
): SpaceAccess {
  const membership = session?.state?.rows.find(({ id }) => id === access.id);
  return membership
    ? {
        ...access,
        role:
          membership.left || access.organizationCeiling
            ? "Viewer"
            : membership.role,
      }
    : access;
}

export function framePerson(id: string) {
  const actor = person(id);
  return (
    actor && {
      name: actor.name,
      initial: actor.initial,
      email: actor.email,
    }
  );
}

export function contentWritable({ role, availability }: SpaceAccess) {
  return role !== "Viewer" && availability === "ready";
}

export function spaceLead({ role }: SpaceAccess) {
  return role === "Owner" || role === "Admin";
}
