import { z } from "zod";

import { endpoint } from "./endpoint";
import { spaceFileSummarySchema } from "./files";
import { requestDetail } from "./requests";
import { spaceMemberGroup, spaceRole } from "./space-members";
import {
  resultDecision,
  resultOpenNote,
  resultVerifiedItem,
  taskCheckpoint,
  taskRef,
  taskResult,
  taskResultVersion,
  taskSummary,
  taskVerdict,
  verifiedOutcome,
} from "./tasks";

const opaque = z.string().min(1);
const chapter = z.number().int().positive();
const outlineRequest = requestDetail.extend({ due: z.string().nullable() });
const object = <Kind extends string, Record extends z.ZodType>(
  kind: Kind,
  record: Record,
) =>
  z.object({
    kind: z.literal(kind),
    id: opaque,
    chapter,
    at: z.string(),
    result_version: z.number().int().positive().optional(),
    item_key: opaque.optional(),
    record,
  });

export const taskOutline = z.object({
  kind: z.literal("task"),
  task_id: opaque,
  key: taskRef,
  revision: opaque,
  next_cursor: opaque.nullable(),
  header: z
    .object({
      summary: taskSummary,
      started_at: z.string().nullable(),
      ended_at: z.string().nullable(),
      latest_chapter: chapter.nullable(),
      draft: taskResult.nullable(),
      waits: z.array(outlineRequest),
      proposals: z.array(outlineRequest),
      request_links: z.array(opaque),
      files: z.array(spaceFileSummarySchema),
      children: z.array(taskSummary),
    })
    .partial()
    .optional(),
  chapters: z.array(
    z.object({
      number: chapter,
      headline: z.string(),
      at: z.string(),
      closed_at: z.string().nullable(),
      state: z.enum(["closed", "live"]),
      count: z.number().int().nonnegative(),
    }),
  ),
  objects: z.array(
    z.discriminatedUnion("kind", [
      object("checkpoint", taskCheckpoint),
      object("child", taskSummary),
      object("decision", resultDecision),
      object("file", spaceFileSummarySchema),
      object("link_status", spaceFileSummarySchema),
      object("open_note", resultOpenNote),
      object("outcome", outlineRequest),
      object("request", outlineRequest),
      object("request_link", opaque),
      object("result", taskResultVersion),
      object("verdict", taskVerdict),
      object("verification", resultVerifiedItem),
      object("verification_outcome", verifiedOutcome),
    ]),
  ),
});

export const outlineFields = [
  "since",
  "chapter",
  "order",
  "limit",
  "cursor",
] as const;
const argument = z.union([z.string(), z.array(z.string())]).optional();

export const readTaskOutline = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
  input: z.object({
    namespace: opaque,
    space: opaque,
    task: taskRef,
    since: argument,
    chapter: argument,
    order: argument,
    limit: argument,
    cursor: argument,
  }),
  answer: taskOutline,
  surface: "live_view",
  caller: "web_session",
});

const viewerScope = z.object({ namespace: opaque, space: opaque });
const taskViewers = z.object({ people: z.array(z.uuid()) });
export const taskPresence = taskViewers.extend({
  members: z
    .array(spaceMemberGroup.shape.person.extend({ role: spaceRole }))
    .optional(),
});

export const outlineReaderHeader = "X-Lorebay-Reader";

export const readTaskViewers = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/viewers",
  input: viewerScope.extend({ task: taskRef }),
  answer: taskViewers,
  surface: "presence",
  caller: "web_session",
});

export const readSpaceViewers = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/viewers",
  input: viewerScope.extend({ ids: z.string() }),
  answer: z.object({ items: z.array(taskViewers.extend({ id: opaque })) }),
  surface: "presence",
  caller: "web_session",
});
