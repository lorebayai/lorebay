import { routePath } from "../routes";
import { world } from "@lorebay/ui/story-data";
import { formats } from "@lorebay/ui/format";
import type { Request } from "../views/spaces/requests/request";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import { crewPricingWait, goalTarget, requests, stateRequests } from "./inbox";
import { requiredFixture } from "./required-fixture";
import {
  pendingTaskRequests,
  sponsorTaskQuestion,
  taskReviewAsker,
} from "./space-tasks";

const firstRequest = requiredFixture(
  requests.find(({ id }) => id === "R-31"),
  "Crew Rule question",
);
export const partnerRequest: Request = {
  ...firstRequest,
  id: "R-51",
  recordId: "request-demo-partner-terms",
  asker: "Harbor",
  askerId: "partner-harbor",
  assignedToId: "elena",
  askerSponsor: world.me.name,
  question: "Can I use the partner terms as written in the launch note?",
  meanwhile: "Drafting the rest of the launch note.",
  target: {
    ...firstRequest.target,
    title: "Partner launch note",
    objectKey: "T-51",
    objectId: "task-demo-partner-launch-note",
    spaceId: "partner-launch",
    href: routePath("task", {
      namespace: "rowanfield",
      space: "partner-launch",
      key: "T-51",
    }),
  },
  options: [
    { id: "as-written", label: "Use the terms as written", recommended: true },
    { id: "add-example", label: "Add a partner example" },
  ],
};
export const partnerTask: Task = {
  id: requiredFixture(partnerRequest.target.objectKey, "Partner launch note"),
  spaceId: partnerRequest.target.spaceId,
  recordId: partnerRequest.target.objectId,
  key: requiredFixture(partnerRequest.target.objectKey, "Partner launch note"),
  href: partnerRequest.target.href,
  title: partnerRequest.target.title,
  agent: partnerRequest.asker,
  agentId: partnerRequest.askerId,
  waiterId: partnerRequest.assignedToId,
  sponsor: world.me.name,
  group: "waiting",
  status: "waiting",
  reason: partnerRequest.question,
  waiter: world.me.name,
  age: partnerRequest.age,
  minutes: partnerRequest.minutes,
  requests: [
    {
      id: partnerRequest.id,
      recordId: partnerRequest.recordId,
      answererId: partnerRequest.assignedToId,
      taskId: requiredFixture(
        partnerRequest.target.objectKey,
        "Partner launch note",
      ),
      spaceId: partnerRequest.target.spaceId,
      kind: "answer",
      who: partnerRequest.asker,
      verb: "asks",
      title: partnerRequest.question,
      short: partnerRequest.question,
      act: "Answer",
      age: partnerRequest.age,
      answerer: world.me.name,
      options: partnerRequest.options && [...partnerRequest.options],
      meanwhile: partnerRequest.meanwhile,
    },
  ],
};

const { question: pricing, goal: pricingGoal } = crewPricingWait;

function waitMinutes(age: string) {
  const [amount, unit] = age.split(" ");
  return Number(amount) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1);
}

const pricingRequest: Request = {
  id: pricing.id,
  recordId: pricing.recordId,
  kind: pricing.kind,
  asker: pricing.agent,
  assignedTo: pricing.who,
  assignedToId: pricing.whoId,
  question: pricing.q,
  target: goalTarget(pricingGoal),
  age: pricing.age,
  minutes: waitMinutes(pricing.age),
};

type InventoryRecord = { request: Request; queueId: string };

export function requestInventory(
  tasks: readonly Task[],
  partnerScene?: string,
): InventoryRecord[] {
  const base = stateRequests("default", false, true);
  const records = base.flatMap((request): InventoryRecord[] => {
    const { target } = request;
    if (
      request.kind !== "Question" ||
      !request.recordId ||
      target.section !== "tasks"
    )
      return [{ request, queueId: request.id }];
    if (!target.objectId) return [];
    const task = tasks.find(
      (item) =>
        item.spaceId === target.spaceId && item.recordId === target.objectId,
    );
    const question = task?.requests?.find(
      ({ recordId }) => recordId === request.recordId,
    );
    if (!task || !question) return [];
    return [
      {
        queueId: question.id,
        request: {
          ...request,
          id: question.id,
          submittedVersion: question.version,
          question: question.title,
          options: question.options,
          target: {
            ...target,
            objectKey: task.key,
            title: task.title,
            href: task.href,
          },
        },
      },
    ];
  });

  records.push({ request: pricingRequest, queueId: pricingRequest.id });
  if (
    partnerScene === "setup-with-request" ||
    partnerScene === "setup-personal-line"
  )
    records.push({ request: partnerRequest, queueId: partnerRequest.id });
  for (const task of tasks) {
    const spaceId = task.href?.split("/")[2];
    if (!spaceId || !task.href) continue;
    for (const ask of pendingTaskRequests(task)) {
      const fromPerson = sponsorTaskQuestion(ask.id);
      const review = task.group === "review" && !fromPerson;
      if (
        records.some(
          ({ request: record }) =>
            record.target.href === task.href &&
            (record.id === ask.id ||
              (review &&
                ask.id === "review-" + String(task.version) &&
                record.kind === "Review" &&
                (record.submittedVersion === undefined ||
                  record.submittedVersion === task.version))),
        )
      )
        continue;
      const original = task.requests?.find(({ id }) => id === ask.id);
      const worldRequest = world.requests.find(
        (request) =>
          request.id === ask.id &&
          request.space === spaceId &&
          "task" in request &&
          request.task === task.key,
      );
      const age = original?.age ?? task.age;
      const minutes = age
        ? waitMinutes(age)
        : requiredFixture(task.minutes, `Wait age for ${task.key}/${ask.id}`);
      records.push({
        queueId: `${task.href}#request-${ask.id}`,
        request: {
          id: ask.id,
          recordId: ask.recordId,
          kind: review
            ? "Review"
            : original?.kind === "approval"
              ? "Approval"
              : "Question",
          asker: original?.who ?? (review ? taskReviewAsker(task) : task.agent),
          askerSponsor: task.sponsor,
          assignedTo: ask.answerer,
          assignedToId:
            ask.answererId ??
            (ask.answerer === task.waiter ? task.waiterId : undefined),
          askerId: fromPerson ? undefined : task.agentId,
          age: age ?? formats("en").age(minutes),
          minutes,
          question: ask.title,
          ...(fromPerson && { person: true }),
          options: fromPerson ? [] : original?.options,
          meanwhile: original?.meanwhile,
          blocking:
            worldRequest && "blocking" in worldRequest
              ? worldRequest.blocking
              : undefined,
          amount: original?.approval?.amount,
          payee: original?.approval?.payee,
          approvalPeriod: original?.approval?.period,
          askBefore: original?.approval?.gate,
          target: {
            spaceId,
            section: "tasks",
            objectKey: task.key,
            objectId: review ? (task.recordId ?? task.id) : task.recordId,
            title: task.title,
            href: task.href,
          },
          ...(!review && { submittedVersion: ask.version }),
          ...(review && {
            submittedVersion: task.version,
            result: { name: task.result ?? task.title },
          }),
        },
      });
    }
  }
  return records;
}
