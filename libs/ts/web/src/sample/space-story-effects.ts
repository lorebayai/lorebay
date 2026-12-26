import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import {
  memberAnswerKey,
  memberRequestAnswerKey,
  memberTaskAnswerKey,
  type MemberState,
} from "./space-access";
import type { Request } from "../views/spaces/requests/request";
import { pendingTaskRequests, taskRequestKey } from "./space-tasks";

export function endSpaceWork(
  previous: MemberState,
  tasks: readonly Task[],
  goals: readonly GoalListGoal[],
  reason: string,
  at: number,
  kind: "departure" | "archive" = "departure",
  requests: readonly Request[] = [],
): MemberState {
  const departedTasks = { ...previous.departedTasks };
  const releasedPursuits = { ...previous.releasedPursuits };
  const withdrawnTaskRequests = { ...previous.withdrawnTaskRequests };
  const withdrawnGoalRequests = { ...previous.withdrawnGoalRequests };
  const droppedHolds = new Set<string>();

  for (const task of tasks) {
    if (!departedTasks[task.key]) {
      if (task.status === "planned") {
        departedTasks[task.key] = { task, status: "planned", reason, at };
      } else if (
        task.status === "working" ||
        task.status === "quiet" ||
        task.group === "waiting"
      ) {
        departedTasks[task.key] = {
          task,
          status: "canceled",
          reason: kind === "archive" ? "disconnected by Lorebay" : reason,
          at,
        };
      }
    }
    for (const request of pendingTaskRequests(task)) {
      withdrawnTaskRequests[taskRequestKey(task, request.id)] ??= reason;
      droppedHolds.add(memberTaskAnswerKey(task, request));
    }
  }
  for (const goal of goals) {
    if (kind === "departure" && !goal.finished && goal.agent)
      releasedPursuits[goal.key] ??= { agent: goal.agent.name, reason };
    if (goal.request) {
      withdrawnGoalRequests[`${goal.key}:${goal.request.id}`] ??= reason;
      droppedHolds.add(
        memberAnswerKey(
          goal.spaceId,
          goal.id,
          goal.request.recordId ?? goal.request.id,
        ),
      );
    }
  }
  for (const request of requests) {
    const { target, id } = request;
    const answerKey = memberRequestAnswerKey(request);
    if (answerKey) droppedHolds.add(answerKey);
    const key = (target.objectKey ?? target.href ?? target.spaceId) + ":" + id;
    if (target.section === "goals") withdrawnGoalRequests[key] ??= reason;
    else withdrawnTaskRequests[key] ??= reason;
  }
  return {
    ...previous,
    departedTasks,
    releasedPursuits,
    withdrawnTaskRequests,
    withdrawnGoalRequests,
    answers: Object.fromEntries(
      Object.entries(previous.answers).filter(
        ([key, answer]) => answer?.due === undefined || !droppedHolds.has(key),
      ),
    ),
  };
}
