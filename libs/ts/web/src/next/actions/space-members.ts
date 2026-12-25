"use server";

import { z } from "zod";

import {
  addMember,
  changeMember,
  leaveSpace,
  listSpaceRequests,
  removeMember,
  spaceRole,
  type SpaceMemberWrite,
  type SpaceRequestSummary,
} from "../../api/space-members";
import { listTasks, readTask, type TaskSummary } from "../../api/tasks";
import { isReleased } from "../../capabilities";
import { liveSlug } from "../../live/scope";
import type { WebMessageKey } from "../../../messages";
import { requestAddress } from "../../server/address";
import { call, WebApiError } from "../../server/caller";
import { readReleasedSurfaces } from "../../server/discovery";
import { requireViewer } from "../../server/session";
import type { ActionResult } from "../../shell/action-result";
import { answerAction } from "./answer-action";

const usernameSegment = z
  .string()
  .trim()
  .min(1)
  .refine(
    (value) => !value.includes("/") && value !== "." && value !== "..",
    "Invalid username.",
  );

const addSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  person: usernameSegment,
  role: spaceRole.optional(),
  idempotencyKey: z.uuidv7(),
});

const changeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  member: usernameSegment,
  /** The sponsor's ID when `member` is an agent's ID. */
  sponsor: z.uuid().optional(),
  role: spaceRole,
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const leaveSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  goals: z.record(z.string(), z.string()).optional(),
  requests: z.string().optional(),
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const removeSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  member: usernameSegment,
  confirm: z.literal(true).optional(),
  idempotencyKey: z.uuidv7(),
});

const previewAgentItem = z.object({
  kind: z.literal("agent"),
  agent_id: z.string(),
  agent_name: z.string(),
  tasks_canceled: z.number().int().nonnegative(),
  planned_tasks_returned: z.number().int().nonnegative(),
  requests_withdrawn: z.number().int().nonnegative(),
  goals_released: z.number().int().nonnegative().optional(),
});

const previewGoalItem = z.object({
  kind: z.literal("goal"),
  goal_id: z.string(),
  key: z.string(),
  title: z.string(),
  recipient: z.object({
    id: z.string(),
    username: z.string(),
    name: z.string(),
  }),
});

const previewRequestsItem = z.object({
  kind: z.literal("requests"),
  count: z.number().int().nonnegative(),
  recipient: z.object({
    id: z.string(),
    username: z.string(),
    name: z.string(),
  }),
});

export type RemovalPreviewAgent = Omit<
  z.infer<typeof previewAgentItem>,
  "kind"
>;

export type RemovalPreviewRequests = Omit<
  z.infer<typeof previewRequestsItem>,
  "kind"
>;

const previewViewerSchema = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  memberId: z.string().min(1),
  agentIds: z.array(z.string().min(1)),
});

export type ViewerPreviewAgent = Omit<
  z.infer<typeof previewAgentItem>,
  "kind" | "agent_name"
>;

export type ViewerPreview = {
  agents: ViewerPreviewAgent[];
  passingRequests: number;
};

export type RemovalPreviewGoal = Omit<z.infer<typeof previewGoalItem>, "kind">;

export type RemovalPreview = {
  agents: RemovalPreviewAgent[];
  goals: RemovalPreviewGoal[];
  requests: RemovalPreviewRequests[];
};

export type MemberRemovalAnswer =
  { kind: "removed" } | ({ kind: "preview" } & RemovalPreview);

export type LeaveSpaceAnswer =
  { kind: "left" } | ({ kind: "preview" } & RemovalPreview);

const unavailableMessage =
  "Lorebay couldn’t get the result of this change. Try again.";

async function ensureMembersPageReleased(): Promise<void> {
  await requireViewer(await requestAddress());
  if (!isReleased("space_pages", await readReleasedSurfaces())) {
    throw new WebApiError(
      403,
      "access.denied",
      "problem",
      "This space’s Members page is unavailable.",
    );
  }
}

function formatActionFailure(result: {
  code: string;
  detail?: string;
  messageKey?: WebMessageKey;
  fieldErrors?: readonly { field: string; detail: string }[];
}): ActionResult<never> {
  return {
    ok: false,
    code: result.code,
    detail: result.fieldErrors?.[0]?.detail ?? result.detail,
    messageKey: result.messageKey,
  };
}

function invalidPreviewError(): WebApiError {
  return new WebApiError(422, "server.invalid_answer", "invalid_answer");
}

function parseRemovalPreview(preview: unknown): RemovalPreview {
  if (!Array.isArray(preview)) throw invalidPreviewError();

  const agents: RemovalPreviewAgent[] = [];
  const goals: RemovalPreviewGoal[] = [];
  const requests: RemovalPreviewRequests[] = [];

  for (const item of preview) {
    if (typeof item === "string") continue;
    if (typeof item !== "object" || item === null || Array.isArray(item)) {
      throw invalidPreviewError();
    }
    const kind = (item as { kind?: unknown }).kind;
    if (typeof kind !== "string") throw invalidPreviewError();

    if (kind === "agent") {
      const parsed = previewAgentItem.safeParse(item);
      if (!parsed.success) throw invalidPreviewError();
      const {
        agent_id,
        agent_name,
        tasks_canceled,
        planned_tasks_returned,
        requests_withdrawn,
        goals_released,
      } = parsed.data;
      agents.push({
        agent_id,
        agent_name,
        tasks_canceled,
        planned_tasks_returned,
        requests_withdrawn,
        ...(goals_released === undefined ? {} : { goals_released }),
      });
      continue;
    }

    if (kind === "goal") {
      const parsed = previewGoalItem.safeParse(item);
      if (!parsed.success) throw invalidPreviewError();
      const { goal_id, key, title, recipient } = parsed.data;
      goals.push({ goal_id, key, title, recipient });
      continue;
    }

    if (kind === "requests") {
      const parsed = previewRequestsItem.safeParse(item);
      if (!parsed.success) throw invalidPreviewError();
      const { count, recipient } = parsed.data;
      requests.push({ count, recipient });
    }
  }

  return { agents, goals, requests };
}

const activeTaskGroups = new Set<string>([
  "working",
  "waiting_on_people",
  "to_review",
  "failed_or_quiet",
]);

async function walkTaskGroupRemaining(
  namespace: string,
  space: string,
  startCursor: string | null,
): Promise<TaskSummary[]> {
  const extra: TaskSummary[] = [];
  let cursor = startCursor ?? undefined;
  while (cursor) {
    const page = await call(listTasks, {
      namespace,
      space,
      limit: 20,
      cursor,
    });
    extra.push(...page.items);
    const next = page.next_cursor ?? undefined;
    if (next === cursor) break;
    cursor = next;
  }
  return extra;
}

async function walkPendingRequests(
  namespace: string,
  space: string,
): Promise<SpaceRequestSummary[]> {
  const items: SpaceRequestSummary[] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listSpaceRequests, {
      namespace,
      space,
      status: "pending",
      limit: 100,
      cursor,
    });
    items.push(...page.items);
    const next = page.next_cursor ?? undefined;
    if (next === cursor) break;
    cursor = next;
  } while (cursor);
  return items;
}

export async function previewViewerRoleAction(
  input: z.input<typeof previewViewerSchema>,
): Promise<ActionResult<ViewerPreview>> {
  const checked = previewViewerSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { namespace, space, memberId, agentIds } = checked.data;
  const result = await answerAction(async (): Promise<ViewerPreview> => {
    await ensureMembersPageReleased();
    const agentSet = new Set(agentIds);
    const counts = new Map<string, ViewerPreviewAgent>(
      agentIds.map((id) => [
        id,
        {
          agent_id: id,
          tasks_canceled: 0,
          planned_tasks_returned: 0,
          requests_withdrawn: 0,
        },
      ]),
    );

    const [firstTasks, pendingRequests] = await Promise.all([
      agentIds.length > 0
        ? call(listTasks, { namespace, space, limit: 20 })
        : Promise.resolve(undefined),
      walkPendingRequests(namespace, space),
    ]);

    const taskByAgent = new Map<string, string>();
    const canceledTaskIds = new Map<string, string>();

    if (firstTasks) {
      const remainingActive = await Promise.all(
        (firstTasks.groups ?? [])
          .filter(
            (group) =>
              activeTaskGroups.has(group.group) && group.next_cursor !== null,
          )
          .map((group) =>
            walkTaskGroupRemaining(namespace, space, group.next_cursor),
          ),
      );
      const allActive = [
        ...firstTasks.items.filter(
          (item) => item.group !== null && activeTaskGroups.has(item.group),
        ),
        ...remainingActive.flat(),
      ];

      const claimed: { task: TaskSummary; holder: string }[] = [];
      for (const task of allActive) {
        if (task.state !== "working" && task.state !== "waiting") continue;
        const holder = task.holder_id ?? task.agent_id;
        if (!holder || !agentSet.has(holder)) continue;
        const entry = counts.get(holder);
        if (!entry) continue;
        taskByAgent.set(task.task_id, holder);
        if (task.planner === null) {
          entry.tasks_canceled += 1;
          canceledTaskIds.set(task.task_id, holder);
        } else {
          claimed.push({ task, holder });
        }
      }

      const parentIds = [
        ...new Set(
          claimed.flatMap(({ task }) =>
            task.parent?.task_id ? [task.parent.task_id] : [],
          ),
        ),
      ];
      const canceledParents = new Set(
        (
          await Promise.all(
            parentIds.map(async (id) => {
              const parent = await call(readTask, {
                namespace,
                space,
                task: id,
              });
              return parent.state === "canceled" ? id : null;
            }),
          )
        ).filter((id) => id !== null),
      );
      const cascaded = new Set<string>();
      for (const { task, holder } of claimed) {
        const parentId = task.parent?.task_id;
        if (!parentId || !canceledParents.has(parentId)) continue;
        cascaded.add(task.task_id);
        canceledTaskIds.set(task.task_id, holder);
        const entry = counts.get(holder);
        if (entry) entry.tasks_canceled += 1;
      }

      const plannedCursor =
        firstTasks.groups?.find((group) => group.group === "planned")
          ?.next_cursor ?? null;
      const remainingPlanned =
        canceledTaskIds.size > 0 && plannedCursor
          ? await walkTaskGroupRemaining(namespace, space, plannedCursor)
          : [];
      const planned =
        canceledTaskIds.size > 0
          ? [
              ...firstTasks.items.filter((item) => item.group === "planned"),
              ...remainingPlanned,
            ]
          : [];

      // Becoming a Viewer cancels the descendants of a canceled task: its
      // planned tasks and the claimed ones the affected agents hold.
      let added = canceledTaskIds.size > 0;
      while (added) {
        added = false;
        for (const task of planned) {
          if (
            task.state !== "planned" ||
            task.planner === null ||
            canceledTaskIds.has(task.task_id)
          ) {
            continue;
          }
          const parentId = task.parent?.task_id;
          const agentId = parentId ? canceledTaskIds.get(parentId) : undefined;
          if (!agentId) continue;
          canceledTaskIds.set(task.task_id, agentId);
          taskByAgent.set(task.task_id, agentId);
          const entry = counts.get(agentId);
          if (entry) entry.tasks_canceled += 1;
          added = true;
        }
        for (const { task, holder } of claimed) {
          if (cascaded.has(task.task_id)) continue;
          const parentId = task.parent?.task_id;
          if (!parentId || !canceledTaskIds.has(parentId)) continue;
          cascaded.add(task.task_id);
          canceledTaskIds.set(task.task_id, holder);
          const entry = counts.get(holder);
          if (entry) entry.tasks_canceled += 1;
          added = true;
        }
      }
      for (const { task, holder } of claimed) {
        if (cascaded.has(task.task_id)) continue;
        const entry = counts.get(holder);
        if (entry) entry.planned_tasks_returned += 1;
      }
    }

    const withdrawnRequestIds = new Set<string>();
    let passingRequests = 0;
    for (const request of pendingRequests) {
      if (request.status !== "pending") continue;
      if (!request.agent_join) {
        const taskAgent = request.task
          ? taskByAgent.get(request.task.task_id)
          : undefined;
        const requesterAgent =
          !request.task &&
          request.requester_agent_id &&
          agentSet.has(request.requester_agent_id)
            ? request.requester_agent_id
            : undefined;
        const agentId = requesterAgent ?? taskAgent;
        if (agentId) {
          withdrawnRequestIds.add(request.id);
          const entry = counts.get(agentId);
          if (entry) entry.requests_withdrawn += 1;
          continue;
        }
      }
      if (request.waits_on?.id === memberId) {
        passingRequests += 1;
      }
    }

    return {
      agents: Array.from(counts.values()),
      passingRequests,
    };
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

export async function addMemberAction(
  input: z.input<typeof addSchema>,
): Promise<ActionResult<SpaceMemberWrite>> {
  const checked = addSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async () => {
    await ensureMembersPageReleased();
    return call(addMember, payload, { idempotencyKey });
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

export async function changeMemberAction(
  input: z.input<typeof changeSchema>,
): Promise<ActionResult<SpaceMemberWrite>> {
  const checked = changeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async () => {
    await ensureMembersPageReleased();
    return call(changeMember, payload, { idempotencyKey });
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

export async function leaveSpaceAction(
  input: z.input<typeof leaveSchema>,
): Promise<ActionResult<LeaveSpaceAnswer>> {
  const checked = leaveSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async (): Promise<LeaveSpaceAnswer> => {
    await ensureMembersPageReleased();
    try {
      await call(
        leaveSpace,
        {
          namespace: payload.namespace,
          space: payload.space,
          confirm: payload.confirm ?? false,
          ...(payload.goals ? { goals: payload.goals } : {}),
          ...(payload.requests ? { requests: payload.requests } : {}),
        },
        { idempotencyKey },
      );
      return { kind: "left" };
    } catch (error) {
      if (
        payload.confirm ||
        !(error instanceof WebApiError) ||
        error.kind !== "problem" ||
        error.status !== 422 ||
        !error.fieldErrors?.some(({ field }) => field === "confirm")
      ) {
        throw error;
      }
      return {
        kind: "preview",
        ...parseRemovalPreview(error.preview),
      };
    }
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}

export async function removeMemberAction(
  input: z.input<typeof removeSchema>,
): Promise<ActionResult<MemberRemovalAnswer>> {
  const checked = removeSchema.safeParse(input);
  if (!checked.success) return { ok: false, code: "rejected" };
  const { idempotencyKey, ...payload } = checked.data;
  const result = await answerAction(async (): Promise<MemberRemovalAnswer> => {
    await ensureMembersPageReleased();
    try {
      await call(
        removeMember,
        {
          namespace: payload.namespace,
          space: payload.space,
          member: payload.member,
          confirm: payload.confirm ?? false,
        },
        { idempotencyKey },
      );
      return { kind: "removed" };
    } catch (error) {
      if (
        payload.confirm ||
        !(error instanceof WebApiError) ||
        error.kind !== "problem" ||
        error.status !== 422 ||
        !error.fieldErrors?.some(({ field }) => field === "confirm")
      ) {
        throw error;
      }
      return {
        kind: "preview",
        ...parseRemovalPreview(error.preview),
      };
    }
  }, unavailableMessage);
  return result.ok ? result : formatActionFailure(result);
}
