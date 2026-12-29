import { z } from "zod";

import { liveSlug } from "../live/scope";
import { vendor } from "./decision-review";
import { endpoint, type Endpoint } from "./endpoint";

const scope = z.object({
  namespace: z.string(),
  read_ms_ago: z.number().int().nonnegative().optional(),
  switcher: z
    .array(z.string())
    .max(100)
    .readonly()
    .transform((ids) => (ids.length ? ids.join(",") : undefined))
    .optional(),
});

export const watchChanges = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/changes",
  input: scope,
  answer: z.never(),
  surface: "live",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export const watchSpaceChanges = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/spaces/{space}/changes",
  input: scope.extend({ space: z.string(), live_view: z.string().optional() }),
  answer: z.never(),
  surface: "live",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

const uuid = z.uuid();
const count = z.number().int().nonnegative();
const cursor = z.string().min(1);
const paging = z.object({
  limit: z.number().int().min(1).max(100).optional(),
  cursor: cursor.optional(),
});
const filters = z.strictObject({
  agent: uuid.optional(),
  person: uuid.optional(),
  kind: z.array(z.string().min(1)).readonly().optional(),
});
const feedScope = filters.extend({
  namespace: liveSlug,
  space: z.string().min(1).optional(),
  goal: z.string().min(1).optional(),
});
const identity = z.object({ id: uuid, slug: z.string(), name: z.string() });
const feedNamespace = identity.extend({
  kind: z.enum(["org", "personal"]),
  person_name: z.string().optional(),
});
const feedRecord = z.object({
  kind: z.string(),
  id: z.string(),
  version: z.number().int().nullable(),
  key: z.string().nullable(),
  path: z.string().nullable(),
  short_link: z.string().nullable(),
});
const feedLine = z.object({
  kind: z.string(),
  actor: identity
    .pick({ id: true, name: true })
    .extend({
      kind: z.enum(["person", "agent"]),
      former: z.boolean().optional(),
      sponsor: identity
        .pick({ id: true, name: true })
        .extend({ former: z.boolean().optional() })
        .nullable(),
      vendor: vendor.optional(),
    })
    .nullable(),
  text: z.string(),
  text_names_actor: z.boolean().optional(),
  at: z.string(),
  records: z.array(feedRecord),
  counts: z.record(z.string(), count),
  changes: z.array(uuid),
  request: z.object({ kind: z.string(), blocking: z.boolean() }).optional(),
  result: z
    .object({ headline: z.string().nullable(), removed: z.boolean() })
    .optional(),
  label_count: count.optional(),
  get folded(): z.ZodArray<typeof feedLine> {
    return z.array(feedLine);
  },
});
const feedCard = z.object({
  id: uuid,
  requested_ids: z.array(uuid).optional(),
  space: identity,
  record: z.object({
    kind: z.string(),
    id: z.string(),
    key: z.string().nullable(),
    title: z.string(),
    state: z.string().nullable(),
    review: z.string().nullish(),
    short_link: z.string().nullable(),
  }),
  newest_at: z.string(),
  first_at: z.string(),
  count,
  lines: z.array(feedLine),
});

export type FeedCard = z.output<typeof feedCard>;

export function feedSentenceNamesActor(line: FeedCard["lines"][number]) {
  return line.text_names_actor === true;
}

const requestChipEntries = [
  ["question", "Question"],
  ["approval", "Approval"],
  ["proposal", "Review"],
  ["goal_proposal", "Goal decision"],
  ["result", "Review"],
  ["achievement", "Goal decision"],
] as const;
const requestChips: ReadonlyMap<
  string,
  (typeof requestChipEntries)[number][1]
> = new Map(requestChipEntries);

export function feedRequestKind(request: FeedCard["lines"][number]["request"]) {
  return request && requestChips.get(request.kind);
}

export const listFeed = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/feed",
  input: feedScope.extend({
    ...paging.shape,
    since: z.string().optional(),
    before: z.string().optional(),
    before_card: uuid.optional(),
    cards: z.array(uuid).min(1).max(100).readonly().optional(),
    include_muted: z.boolean().optional(),
  }),
  answer: z.object({
    namespace: feedNamespace,
    space: identity.nullable(),
    items: z.array(feedCard),
    total: count,
    next_cursor: cursor.nullable(),
    next_before: z.object({ at: z.string(), card: uuid.nullable() }).nullable(),
  }),
  surface: "feed",
  caller: "web_session",
});

const seenRead = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/since-you-looked",
  surface: "seen_state",
  caller: "web_session",
} as const;
const mutes = z.enum(["apply", "show"]);
const asOf = z.string().min(1);
const seenScope = z.object({ namespace: liveSlug });
const cursorAnswer = z.object({ next_cursor: cursor.nullable() });

export const getUnseenCards = endpoint({
  ...seenRead,
  input: feedScope
    .extend({ ...paging.shape, mutes: mutes.optional() })
    .transform((input) => ({ ...input, read: "unseen_cards" })),
  answer: cursorAnswer.extend({
    items: z.array(z.object({ id: uuid, newest_at: z.string() })),
    more: z.array(z.object({ id: uuid, count })).optional(),
    muted: z.object({ agents: count, goals: count }),
    as_of: asOf,
  }),
});

export const getCardStates = endpoint({
  ...seenRead,
  input: seenScope
    .extend({
      cards: z.array(uuid).min(1).max(100).readonly(),
      mutes: mutes.optional(),
    })
    .transform((input) => ({ ...input, read: "card_states" })),
  answer: z.object({
    items: z.array(
      z.object({
        id: uuid,
        unseen: z.boolean(),
        unseen_changes: z.array(uuid),
      }),
    ),
    as_of: asOf,
  }),
});

export const getUnseenCounts = endpoint({
  ...seenRead,
  input: seenScope
    .extend({ bars: z.number().int().min(1).max(8).optional() })
    .transform((input) => ({ ...input, read: "counts" })),
  answer: z.object({
    bars: z.array(
      z.object({ space: uuid, by_kind: z.record(z.string(), count) }),
    ),
  }),
});

export const getSpaceUnseenCounts = endpoint({
  ...seenRead,
  input: seenScope
    .extend({ space: z.string().min(1) })
    .transform((input) => ({ ...input, read: "counts" })),
  answer: z.object({ by_kind: z.record(z.string(), count) }),
});

export const getChangedSpaces = endpoint({
  ...seenRead,
  input: seenScope
    .extend({
      ...paging.shape,
      spaces: z.array(uuid).min(1).max(100).readonly().optional(),
    })
    .refine(
      ({ spaces, cursor, limit }) =>
        !spaces || (cursor === undefined && limit === undefined),
    )
    .transform((input) => ({ ...input, read: "changed_spaces" })),
  answer: cursorAnswer.extend({ items: z.array(z.object({ id: uuid })) }),
});

const taskId = z.string().regex(/^[0-7][0-9abcdefghjkmnpqrstvwxyz]{25}$/u);
const openObject = z.discriminatedUnion("kind", [
  z.strictObject({ kind: z.literal("task"), id: taskId }),
  z.strictObject({ kind: z.enum(["knowledge", "request", "space"]), id: uuid }),
]);
const markAll = z
  .strictObject({
    kind: z.literal("all"),
    as_of: asOf,
    space: z.string().min(1).optional(),
    goal: z.string().min(1).optional(),
    task: z.string().min(1).optional(),
    filters: filters.optional(),
    mutes: mutes.optional(),
  })
  .refine(({ task, mutes }) => task !== undefined || mutes !== undefined);
const seenMark = z.discriminatedUnion("kind", [
  markAll,
  z.strictObject({ kind: z.literal("card"), card: uuid, as_of: asOf, mutes }),
  z.strictObject({
    kind: z.literal("open"),
    object: openObject,
    request: uuid.nullable(),
  }),
  z.strictObject({
    kind: z.literal("records"),
    records: z
      .array(z.union([uuid, taskId]))
      .min(1)
      .max(1000)
      .readonly(),
  }),
]);
const namespaceMark = z.strictObject({
  namespace: liveSlug,
  mark: markAll.refine(
    ({ space, task, goal }) =>
      space === undefined && task === undefined && goal === undefined,
  ),
});
const spaceMark = z.strictObject({
  namespace: liveSlug,
  space: liveSlug,
  mark: seenMark,
});
export const seenMarkRequest = z.union([spaceMark, namespaceMark]);
export type SeenMark = z.input<typeof seenMark>;

const writeMark = {
  method: "POST",
  answer: z.object({ outcome: z.literal("done"), marked: count }),
  surface: "seen_state",
  caller: "web_session",
} as const;

export const markNamespaceSeen = endpoint({
  ...writeMark,
  path: "/v1/namespaces/{namespace}/mark-seen",
  input: namespaceMark,
});

export const markSpaceSeen = endpoint({
  ...writeMark,
  path: "/v1/namespaces/{namespace}/spaces/{space}/mark-seen",
  input: spaceMark,
});
