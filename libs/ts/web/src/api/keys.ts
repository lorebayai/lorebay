import { z } from "zod";

import type { Endpoint } from "./endpoint";
import { fileVersionSelector } from "./files";

const scope = z.object({ id: z.string(), slug: z.string() });
const object = z.object({
  id: z.string(),
  short_link: z.string(),
  address: z.string(),
  namespace: scope,
  space: scope.extend({ name: z.string().optional() }).nullish(),
  version: z.number().int().positive().optional(),
  latest_version: z.number().int().positive().optional(),
  notice: z.string().nullish(),
});
const key = z.object({ key: z.string() });
const path = z.object({ path: z.string() });
const linkedSpace = scope.extend({
  name: z.string(),
  visibility: z.enum(["open", "private"]).optional(),
});

export const getLink = {
  method: "GET",
  path: "/v1/namespaces/{namespace}/links/{token}",
  input: z.object({
    namespace: z.string(),
    token: z.string(),
    v: z.union([z.number().int().positive(), fileVersionSelector]).optional(),
    r: z.number().int().positive().optional(),
    compare: z.string().optional(),
    expect: z.enum(["r", "g", "t", "k", "f", "s", "c", "u"]).optional(),
    offer_join: z.boolean().optional(),
  }),
  answer: z.discriminatedUnion("kind", [
    object.omit({ id: true }).extend({
      kind: z.literal("task"),
      task_id: z.string(),
      ...key.shape,
    }),
    object.extend({ kind: z.enum(["goal", "suggestion"]), ...key.shape }),
    object.extend({
      kind: z.literal("space"),
      space: linkedSpace,
      key: z.string().optional(),
      path: z.string().optional(),
      join_offer: z.literal(true).optional(),
    }),
    object.extend({ kind: z.literal("request"), key: z.string().nullable() }),
    object
      .extend({
        kind: z.enum(["file", "knowledge"]),
        key: z.string().optional(),
        ...path.partial().shape,
      })
      .refine(({ key, path }) => key !== undefined || path !== undefined),
    z.object({ kind: z.literal("consent_hand_off"), request: z.string() }),
    z.object({
      kind: z.literal("step_up_hand_off"),
      decision: z.string(),
      name: z.string().nullish(),
    }),
  ]),
  surface: "short_links",
  caller: "web_session",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;
