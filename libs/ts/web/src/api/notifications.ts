import { z } from "zod";

import type { Endpoint } from "./endpoint";
import { notMe } from "./requests";

const named = z.object({ id: z.string(), name: z.string() });
const agent = named.extend({ sponsor: named.nullable().optional() });
export type InboxAgent = z.output<typeof agent>;
const scoped = named.extend({ slug: z.string() });
const inboxNamespace = scoped.extend({
  kind: z.enum(["org", "personal"]),
  person_name: z.string().optional(),
});
const update = z.object({
  id: z.string(),
  kind: z.string(),
  label: z.string(),
  text: z.string(),
  occurred_at: z.iso.datetime({ offset: true }),
  account: z.boolean(),
  org: named.nullable(),
  space: scoped.nullable(),
  agent: agent.nullable(),
  record_id: z.string().nullable(),
  record_key: z.string().nullable(),
  short_link: z.string().nullable(),
});
const onOff = z.enum(["on", "off"]);
const digest = z.object({
  frequency: z.enum(["daily", "weekly", "off"]),
  hour: z.string().regex(/^(?:[01][0-9]|2[0-3]):00$/),
  skip_quiet_days: onOff,
});
const settings = z.object({
  waiting_on_you: onOff,
  digest: digest.extend({ time_zone: z.string() }),
  always_sent: z.string(),
});

export type NotificationSettings = z.output<typeof settings>;

const inboxUpdate = update.extend({
  position: z.string(),
  read: z.boolean(),
  record_title: z.string().nullable(),
  request_id: z.string().optional(),
  task_activity: z.string().optional(),
  not_me: notMe.optional(),
});
export type InboxUpdate = z.output<typeof inboxUpdate>;

export const listInbox = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/inbox",
  input: z.object({
    namespace: z.string(),
    limit: z.number().int().min(1).max(100).optional(),
    cursor: z.string().optional(),
    after: z.string().optional(),
    space: z.string().optional(),
    kind: z
      .enum([
        "requests",
        "results_and_tasks",
        "goals",
        "people_and_spaces",
        "security",
      ])
      .optional(),
    agent: z.string().optional(),
    order: z.enum(["newest", "oldest"]).optional(),
    unread: z.boolean().optional(),
    new_work: z.boolean().optional(),
  }),
  answer: z.object({
    items: z.array(inboxUpdate),
    next_cursor: z.string().nullable(),
    total: z.number().int().nonnegative(),
    namespace: inboxNamespace,
  }),
  surface: "inbox",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getInboxCounts = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/inbox/counts",
  input: z.object({ namespace: z.string() }),
  answer: z.object({
    new_work: z.number().int().nonnegative(),
    unread: z.number().int().nonnegative(),
  }),
  surface: "inbox",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getInboxUpdate = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/inbox/{update}",
  input: z.object({ namespace: z.string(), update: z.string() }),
  answer: update.extend({
    records: z.array(
      z.object({
        kind: z.string().optional(),
        id: z.string().optional(),
        key: z.string(),
        title: z.string().optional(),
        state: z.string().optional(),
        short_link: z.string().optional(),
        read_command: z.string().optional(),
      }),
    ),
    not_me_command: z.string().nullable(),
    not_me: notMe.nullable(),
    action: z.object({ label: z.string(), url: z.string() }).nullable(),
  }),
  surface: "inbox",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const markInboxRead = {
  method: "POST",
  path: "/v1/namespaces/{namespace}/inbox/mark-read",
  input: z.union([
    z.strictObject({
      namespace: z.string(),
      update: z.string(),
      read: z.boolean(),
    }),
    z.strictObject({ namespace: z.string(), through: z.string() }),
    z.strictObject({ namespace: z.string(), task: z.string() }),
  ]),
  answer: z.object({
    outcome: z.literal("done"),
    marked: z.number().int().nonnegative(),
  }),
  surface: "inbox",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const getNotificationSettings = {
  method: "GET",
  path: "/v1/me/notification-settings",
  input: z.object({}),
  answer: settings,
  surface: "notifications",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const changeNotificationSettings = {
  method: "PATCH",
  path: "/v1/me/notification-settings",
  input: z.object({
    waiting_on_you: onOff.optional(),
    digest: digest.partial().optional(),
  }),
  answer: settings.extend({ outcome: z.literal("done") }),
  surface: "notifications",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const unsubscribe = {
  method: "PATCH",
  path: "/v1/me/notification-settings",
  input: z.strictObject({
    unsubscribe_token: z
      .string()
      .max(512)
      .regex(/^[A-Za-z0-9_-]+$/),
  }),
  answer: z.object({
    outcome: z.literal("done"),
    category: z.enum(["waiting_on_you", "digest"]),
  }),
  surface: "unsubscribe",
  caller: "none",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
