import { manyAgents } from "./org-members-states";
import {
  memberAnswerForTask,
  memberAnswerForRequest,
  memberRequestAnswerKey,
  memberTaskAnswerKey,
} from "./space-access";
import { crewPricingWait } from "./inbox";
import { requiredFixture } from "./required-fixture";
import type {
  RosterAgent,
  RosterPerson,
  SpaceRole,
} from "../views/spaces/spaces/members/members-model";
import type { RemovalData } from "../views/spaces/spaces/remove-someone/remove-someone-view";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import { roles } from "../views/spaces/spaces/members/members-model";
import { agent, member, world } from "@lorebay/ui/story-data";
import { spaceMemberFaces } from "./spaces";
import { crewAgentMembers, spaceAgentMembers } from "./people";
import { goalAddress, listGoalFixtures } from "./space-goals";
import { taskAddress } from "./task-address";
import {
  seniorCrewOwner,
  knowledgeAskerKey,
  withdrawCrewAgentReview,
  type crewRequestRows,
} from "./crew-request-session";
import type { MemberState } from "./space-access";
import {
  pendingTaskRequests,
  taskRequestKey,
  taskReviewAsker,
} from "./space-tasks";

const sourceRoles: Readonly<Record<string, SpaceRole>> = {
  elena: "Owner",
  miles: "Owner",
  priya: "Admin",
  dana: "Viewer",
  alex: "Contributor",
};
export const agentRoles = ["Contributor", "Viewer"] as const;
export function effectiveAgentRole(person: RosterPerson, agent: RosterAgent) {
  return person.role === "Viewer" ? "Viewer" : agent.role;
}

export function personRoleChoices(
  person: RosterPerson,
  people: readonly RosterPerson[],
  reader: SpaceRole,
) {
  if (person.left || (reader !== "Admin" && reader !== "Owner")) return [];
  if (reader !== "Owner" && person.role === "Owner") return [];
  const lastOwner =
    person.role === "Owner" &&
    !people.some(
      ({ id, role, left }) => id !== person.id && role === "Owner" && !left,
    );
  return roles
    .filter(
      (role) =>
        (reader === "Owner" || role !== "Owner") &&
        (!person.capReason || role === "Viewer"),
    )
    .map((role) => ({ role, disabled: lastOwner && role !== "Owner" }));
}
const starts: Readonly<Record<string, string>> = {
  harbor: "Nov 12",
  quill: "Nov 11",
  lark: "Nov 17",
};
type CrewGoalRef = {
  key: string;
  name: string;
  owner: string;
  pursuer?: { name: string; sponsor?: string };
};

export function crewGoalRefs(
  records?: readonly GoalListGoal[],
  space = "crew",
) {
  const goals = new Map<string, CrewGoalRef>(
    world.goals
      .filter((goal) => goal.space === space)
      .map(({ key, name, owner, agent: pursuer, state }) => [
        key,
        {
          key,
          name,
          owner,
          pursuer: state === "achieved" ? undefined : agent(pursuer),
        },
      ]),
  );
  for (const {
    key,
    title: name,
    owner,
    agent: pursuer,
    finished,
    health,
  } of records ?? [])
    goals.set(key, {
      key,
      name,
      owner,
      pursuer:
        !finished && health !== "Proposed" && pursuer
          ? {
              name: pursuer.name,
              sponsor: pursuer.sponsor ?? agent(pursuer.name)?.sponsor,
            }
          : undefined,
    });
  return [...goals.values()];
}

function localGoalRequests(
  state: Pick<
    MemberState,
    | "goalRecords"
    | "goalRequestTransfers"
    | "withdrawnGoalRequests"
    | "spaceId"
    | "answers"
  >,
) {
  const saved = (state.goalRecords ?? []).flatMap((goal) =>
    goal.request && goal.request.id !== "R-33"
      ? [{ goal, request: goal.request }]
      : [],
  );
  const { goal, question } = crewPricingWait;
  const pricing = {
    goal,
    request: {
      id: question.id,
      recordId: question.recordId,
      kind: question.kind,
      asker: question.agent,
      decider: question.who,
      question: question.q,
    },
  };
  const records =
    (state.spaceId ?? "crew") === "crew" &&
    !saved.some(
      (entry) =>
        entry.goal.key === goal.key && entry.request.id === question.id,
    )
      ? [...saved, pricing]
      : saved;
  return records.flatMap(({ goal, request }) => {
    const projected = {
      recordId:
        "recordId" in request && typeof request.recordId === "string"
          ? request.recordId
          : undefined,
      target: {
        spaceId: state.spaceId ?? "crew",
        section: "goals",
        title: goal.key,
        objectKey: goal.key,
        objectId: goal.id,
      },
    } satisfies Parameters<typeof memberAnswerForRequest>[1];
    const id = memberRequestAnswerKey(projected) ?? `${goal.key}:${request.id}`;
    const answer = memberAnswerForRequest(state, projected);
    if (state.withdrawnGoalRequests[id] || (answer && answer.due === undefined))
      return [];
    const recipient = state.goalRequestTransfers[id]?.name ?? request.decider;
    return [{ id, goal, request, recipient }];
  });
}

export function passLocalGoalRequests(
  current: MemberState,
  departing: RosterPerson,
  fallback: RosterPerson | undefined,
  reason: string,
) {
  const goalRequestTransfers = { ...current.goalRequestTransfers };
  const withdrawnGoalRequests = { ...current.withdrawnGoalRequests };
  for (const { id, goal, request, recipient } of localGoalRequests(current)) {
    if (recipient !== departing.name) continue;
    if (request.kind === "offer") {
      withdrawnGoalRequests[id] = reason;
      continue;
    }
    const nextOwner = current.pendingGoals[goal.key]?.lead;
    const lead = current.rows.find(
      (row) =>
        (nextOwner ? row.id === nextOwner : row.name === goal.owner) &&
        row.id !== departing.id &&
        !row.left &&
        row.role !== "Viewer",
    );
    const receiver = lead ?? fallback;
    if (receiver)
      goalRequestTransfers[id] = {
        id: receiver.id,
        name: receiver.name,
        reason,
      };
  }
  return { ...current, goalRequestTransfers, withdrawnGoalRequests };
}
const assignments: Readonly<
  Record<
    string,
    { key: string; title: string; status: string; tone?: RosterAgent["tone"] }
  >
> = {
  lark: {
    key: "T-67",
    title: "Check launch assets",
    status: "Working",
    tone: "good",
  },
  harbor: {
    key: "T-22",
    title: "Launch email schedule",
    status: "Waiting",
    tone: "attention",
  },
};
export function rosterFixtures(state: string, space = "crew"): RosterPerson[] {
  if (space !== "crew") {
    const faces = spaceMemberFaces[space] ?? [];
    const agents = spaceAgentMembers(space);
    return world.members.flatMap(({ id, joined }) => {
      const person = member(id);
      if (!person) return [];
      const sponsored = agents.filter(({ sponsor }) => sponsor === person.name);
      if (!faces.includes(person.name) && !sponsored.length) return [];
      const goals = world.goals.filter(
        (goal) => goal.space === space && goal.owner === person.name,
      );
      const role: SpaceRole =
        (space === "research" && id === "elena") ||
        (space === "ops" && id === "alex")
          ? "Owner"
          : "Contributor";
      return [
        {
          id,
          name: person.name,
          joined,
          role,
          tasks: goals.map((g) => ({
            id: g.key,
            title: "Owns " + g.name,
            name: g.name,
            href: goalAddress(space, g.key),
          })),
          agents: sponsored.map((agent) => ({
            ...agent,
            role: "Contributor" as const,
            status: "Joined",
            reason:
              "Joined " +
              (world.spaces.find((s) => s.id === space)?.name ?? space),
          })),
        },
      ];
    });
  }
  const result = Object.entries(sourceRoles).map(
    ([id, sourceRole]): RosterPerson => {
      const source = requiredFixture(
        member(state === "invite" && id === "dana" ? "jordan" : id),
        id,
      );
      const role =
        state === "not-lead" && id === "miles"
          ? "Contributor"
          : state === "last-owner" && id === "miles"
            ? "Contributor"
            : state === "delegated-add" && id === "elena"
              ? "Contributor"
              : state === "invite" && id === "dana"
                ? "Owner"
                : sourceRole;
      const left = id === "alex" ? "Nov 12" : undefined;
      const goals = world.goals.filter(
        (goal) => goal.space === "crew" && goal.owner === source.name,
      );
      const peopleAgents = crewAgentMembers.filter(
        (agent) => agent.sponsor === source.name,
      );
      return {
        id: source.id,
        name: source.name,
        role,
        joined: source.joined,
        left,
        tasks: goals.map(({ key, name }) => ({
          id: key,
          title: "Owns " + name,
          name,
          href: goalAddress("crew", key),
        })),
        agents: peopleAgents.map((agent) => {
          const info = assignments[agent.id];
          const pendingJoin = state === "agent-ok" && agent.id === "quill";
          return {
            ...agent,
            role: "Contributor",
            joined: starts[agent.id] ?? "Nov 21",
            status: pendingJoin
              ? "Waiting for an OK"
              : (info?.status ?? "Idle"),
            reason: info?.title ?? "No current work",
            tone: pendingJoin ? "attention" : (info?.tone ?? "quiet"),
            task: info && {
              id: info.key,
              title: info.title,
              href: taskAddress({ space: "crew", key: info.key }),
            },
            join: pendingJoin
              ? {
                  id: "quill-join",
                  title: "Let Quill join Crew launch?",
                  description:
                    "Priya Nair’s agent joins as a Contributor. It can read and work in this space.",
                }
              : undefined,
          };
        }),
      };
    },
  );
  if (state === "joined-reach" || state === "remove-empty") {
    const owner = requiredFixture(member("jordan"), "Jordan Ellis");
    result.push({
      id: owner.id,
      name: owner.name,
      role: "Owner",
      joined: "Nov 25",
      throughReach: true,
      tasks: [],
      agents: [],
    });
  }
  if (state === "worst-case") {
    for (const source of [world.worstCase.long, world.worstCase.nonLatin]) {
      result.push({
        id: source.id,
        name: source.name,
        role: "Contributor",
        joined: source.joined,
        tasks: [],
        agents: Array.from(
          { length: source === world.worstCase.long ? 19 : 18 },
          (_, index) => ({
            id: `${source.id}-${String(index)}`,
            name: index
              ? `Archive reader ${String(index)}`
              : source === world.worstCase.long
                ? world.worstCase.agent.name
                : "製品ドキュメント照合エージェント",
            role: "Contributor",
            status: "Idle",
            reason: "No current work",
            tint: 2,
            harness: "claude-code",
          }),
        ),
      });
    }
  }
  return result;
}

function workOfAgent(
  agent: RosterAgent,
  sponsor: string,
  tasks: readonly Task[],
  goals: readonly CrewGoalRef[],
  released: MemberState["releasedPursuits"],
) {
  const assigned = tasks.filter(
    (task) => task.agent === agent.name && task.sponsor === sponsor,
  );
  const active = assigned.filter(
    ({ status }) =>
      status === "waiting" || status === "working" || status === "quiet",
  );
  const activeKeys = new Set(active.map(({ key }) => key));
  return {
    canceled: active.filter(({ origin }) => origin !== "planned"),
    returned: active.filter(({ origin }) => origin === "planned"),
    pursuits: goals.filter(
      ({ key, pursuer }) =>
        pursuer?.name === agent.name &&
        pursuer.sponsor === sponsor &&
        released[key]?.agent !== agent.name,
    ),
    requestTasks: assigned.filter(
      (task) =>
        activeKeys.has(task.key) ||
        (task.group === "review" && taskReviewAsker(task) === agent.name),
    ),
  };
}

export function retireAgentWork(
  current: MemberState,
  sponsor: RosterPerson,
  agents: readonly RosterAgent[],
  tasks: readonly Task[],
  reason: string,
  at: number,
): MemberState {
  const departedTasks = { ...current.departedTasks };
  const withdrawnTaskRequests = { ...current.withdrawnTaskRequests };
  const releasedPursuits = { ...current.releasedPursuits };
  const goals = crewGoalRefs(current.goalRecords, current.spaceId);
  const droppedHolds = new Set<string>();
  const retiredNames = new Set(
    agents.filter(({ join }) => !join).map(({ name }) => name),
  );
  for (const agent of agents) {
    if (agent.join) continue;
    const { canceled, returned, pursuits, requestTasks } = workOfAgent(
      agent,
      sponsor.name,
      tasks,
      goals,
      current.releasedPursuits,
    );
    for (const task of canceled)
      departedTasks[task.key] = { task, status: "canceled", reason, at };
    for (const task of returned)
      departedTasks[task.key] = { task, status: "planned", reason, at };
    for (const { key } of pursuits)
      releasedPursuits[key] = { agent: agent.name, reason };
    for (const task of requestTasks) {
      for (const question of pendingTaskRequests(task)) {
        const answer = memberAnswerForTask(current, task, question);
        if (answer && answer.due === undefined) continue;
        withdrawnTaskRequests[taskRequestKey(task, question.id)] = reason;
        const answerKey = memberTaskAnswerKey(task, question);
        if (answerKey) droppedHolds.add(answerKey);
      }
    }
  }
  return {
    ...current,
    departedTasks,
    withdrawnTaskRequests,
    retiredKnowledgeAskers: {
      ...current.retiredKnowledgeAskers,
      ...Object.fromEntries(
        [...retiredNames].map((name) => [
          knowledgeAskerKey(name, sponsor.name),
          reason,
        ]),
      ),
    },
    releasedPursuits,
    withdrawnGoalRequests: {
      ...current.withdrawnGoalRequests,
      ...Object.fromEntries(
        localGoalRequests(current)
          .filter(({ request }) => retiredNames.has(request.asker))
          .map(({ id }) => [id, reason]),
      ),
    },
    crewRequests: withdrawCrewAgentReview(
      current.crewRequests,
      retiredNames,
      reason,
    ),
    answers: Object.fromEntries(
      Object.entries(current.answers).filter(
        ([key, answer]) => answer?.due === undefined || !droppedHolds.has(key),
      ),
    ),
  };
}

export function reroutePartyReviews(
  current: MemberState,
  subject: RosterPerson,
  tasks: readonly Task[],
  reason: string,
) {
  const outsideLead = seniorCrewOwner(current.rows, subject.id);
  if (!outsideLead) return current;
  const passed = Object.fromEntries(
    tasks.flatMap((task) =>
      task.group === "review" && task.sponsor === subject.name
        ? pendingTaskRequests(task)
            .filter(({ answerer }) => answerer === subject.name)
            .map(
              ({ id }) =>
                [
                  taskRequestKey(task, id),
                  {
                    taskKey: task.key,
                    id: outsideLead.id,
                    name: outsideLead.name,
                    reason,
                  },
                ] as const,
            )
        : [],
    ),
  );
  return {
    ...current,
    passedRequests: { ...current.passedRequests, ...passed },
  };
}

export function taskRequestsWaitingOn(
  tasks: readonly Task[],
  name: string,
  hasRecordedAnswer: (
    task: Task,
    request: ReturnType<typeof pendingTaskRequests>[number],
  ) => boolean,
) {
  return tasks.flatMap((task) =>
    pendingTaskRequests(task)
      .filter(
        (request) =>
          request.answerer === name && !hasRecordedAnswer(task, request),
      )
      .map((request) => ({
        id: taskRequestKey(task, request.id),
        taskKey: task.key,
        answerKey: memberTaskAnswerKey(task, request),
        title: request.title,
      })),
  );
}

export function removalStoryFixture(large: boolean) {
  const person = requiredFixture(
    rosterFixtures("default").find(({ id }) => id === "miles"),
    "the departing contributor",
  );
  const space = requiredFixture(
    world.spaces.find(({ id }) => id === "crew"),
    "the space for member removal",
  ).name;
  const recipients = world.people.filter(({ id }) =>
    ["elena", "priya", "alex", "jordan"].includes(id),
  );
  const lead = requiredFixture(recipients[0], "the lead receiving goals");
  const agents = large
    ? manyAgents.slice(0, 9).map(({ id, name, harness }, index) => ({
        agent: {
          id,
          name,
          harness,
          role: "Contributor" as const,
          status: "Active",
          reason: "",
        },
        tasksCanceled: index < 3 ? 4 : 3,
        requestsWithdrawn: index % 2,
        plannedTasksReturned: index % 2,
      }))
    : [
        {
          agent: requiredFixture(person.agents[0], "the departing agent"),
          tasksCanceled: 1,
        },
      ];
  const goals = large
    ? listGoalFixtures("worst-case", true)
        .slice(0, 8)
        .map(({ id, title }) => ({
          id,
          label: title,
          defaultId: lead.id,
          defaultName: lead.name,
        }))
    : [];
  const requestGroups = large
    ? recipients.map(({ id, name }, index) => ({
        id: `requests:${id}`,
        label: `${String(index + 2)} open requests`,
        count: index + 2,
        defaultId: id,
        defaultName: name,
      }))
    : [];
  return {
    person,
    space,
    readerId: lead.id,
    data: { agents, goals, requestGroups } satisfies RemovalData,
  };
}

export function memberRemoval(
  person: RosterPerson,
  people: readonly RosterPerson[],
  kind: "remove" | "viewer" | "leave",
  readerId: string,
  tasks: readonly Task[],
  hasRecordedAnswer: (
    task: Task,
    request: ReturnType<typeof pendingTaskRequests>[number],
  ) => boolean,
  otherRequests: ReturnType<typeof crewRequestRows>,
  pendingGoals: MemberState["pendingGoals"],
  releasedPursuits: MemberState["releasedPursuits"],
  goalRequests: Pick<
    MemberState,
    | "goalRecords"
    | "goalRequestTransfers"
    | "withdrawnGoalRequests"
    | "spaceId"
    | "answers"
  >,
) {
  const lead = requiredFixture(
    people.find(({ id }) => id === readerId),
    "the current space reader",
  );
  const recipient =
    kind === "remove" ? lead : seniorCrewOwner(people, person.id);
  const recipients = people
    .filter(
      ({ role, id, left }) => role !== "Viewer" && id !== person.id && !left,
    )
    .map(({ id, name }) => ({ id, name }));
  const goals = crewGoalRefs(goalRequests.goalRecords, goalRequests.spaceId);
  const owned = goals.filter((goal) =>
    pendingGoals[goal.key]
      ? pendingGoals[goal.key]?.lead === person.id
      : goal.owner === person.name,
  );
  const work = (key: string, title: string) => ({ id: key, title });
  const openRequests = (task: Task) =>
    pendingTaskRequests(task).filter(
      (request) => !hasRecordedAnswer(task, request),
    );
  const taskDepartures = new Map<string, "canceled" | "planned">();
  const withdrawnRequests = new Set<string>();
  const pendingGoalRequests = localGoalRequests(goalRequests);
  const agents = person.agents.map((agent) => {
    if (agent.join) return { agent };
    const { canceled, returned, pursuits, requestTasks } = workOfAgent(
      agent,
      person.name,
      tasks,
      goals,
      releasedPursuits,
    );
    canceled.forEach(({ key }) => taskDepartures.set(key, "canceled"));
    returned.forEach(({ key }) => taskDepartures.set(key, "planned"));
    const withdrawn = [
      ...requestTasks.flatMap((task) =>
        openRequests(task).map(({ id, title }) => {
          const key = taskRequestKey(task, id);
          withdrawnRequests.add(key);
          return work(key, title);
        }),
      ),
      ...otherRequests
        .filter(({ open, asker }) => open && asker === agent.name)
        .map(({ id, title }) => work(id, title)),
      ...pendingGoalRequests
        .filter(({ request }) => request.asker === agent.name)
        .map(({ id, request }) => work(id, request.question)),
    ];
    return {
      agent,
      tasksCanceled: canceled.length,
      plannedTasksReturned: returned.length,
      requestsWithdrawn: withdrawn.length,
      goalsReleased: pursuits.length,
    };
  });
  const requestTransfers = taskRequestsWaitingOn(
    tasks,
    person.name,
    hasRecordedAnswer,
  ).filter(
    ({ id, taskKey }) =>
      !taskDepartures.has(taskKey) && !withdrawnRequests.has(id),
  );
  const departingAgents = new Set(
    person.agents.filter(({ join }) => !join).map(({ name }) => name),
  );
  const otherTransfers = otherRequests.filter(
    ({ open, recipient, asker }) =>
      open && recipient === person.id && !departingAgents.has(asker),
  );
  const localTransfers = pendingGoalRequests
    .filter(
      ({ recipient, request }) =>
        recipient === person.name &&
        request.kind !== "offer" &&
        !departingAgents.has(request.asker),
    )
    .map(({ id, request }) => ({ id, title: request.question }));
  const passing = [...requestTransfers, ...otherTransfers, ...localTransfers];
  const leadsOnly = otherTransfers.some(({ leadOnly }) => leadOnly);
  return {
    refusal:
      person.role === "Owner" &&
      !people.some(
        ({ role, id, left }) => role === "Owner" && id !== person.id && !left,
      )
        ? "Make someone else Owner first."
        : undefined,
    agents,
    goals: owned.map(({ key, name }) => ({
      id: key,
      label: name,
      defaultId: recipient?.id,
      defaultName:
        recipient?.id === lead.id && kind === "remove"
          ? "you"
          : recipient?.name,
      recipients,
    })),
    requests: passing.length
      ? {
          id: "requests",
          label: `${String(passing.length)} open ${passing.length === 1 ? "request" : "requests"}`,
          count: passing.length,
          defaultId: kind === "viewer" ? undefined : recipient?.id,
          defaultName: kind === "viewer" ? undefined : recipient?.name,
          recipients:
            kind === "viewer"
              ? undefined
              : leadsOnly
                ? recipients.filter(({ id }) =>
                    people.some(
                      (person) =>
                        person.id === id &&
                        (person.role === "Owner" || person.role === "Admin"),
                    ),
                  )
                : recipients,
        }
      : undefined,
  } satisfies RemovalData;
}
