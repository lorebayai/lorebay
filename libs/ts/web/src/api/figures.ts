import { z } from "zod";

import { liveSlug } from "../live/scope";
import { endpoint } from "./endpoint";

const doneLately = z.object({
  window: z.object({
    start: z.string(),
    end: z.string(),
    unit: z.literal("week"),
    time_zone: z.string(),
  }),
  items: z.array(
    z.object({
      refs: z.array(z.object({ id: z.uuid(), name: z.string() })),
      points: z.array(
        z.object({
          start: z.string(),
          accepted: z.number().int().nonnegative(),
          incomplete: z.boolean(),
        }),
      ),
    }),
  ),
});

export type DoneLatelyFigure = z.output<typeof doneLately>;

export const getDoneLately = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/figures/done-lately",
  input: z.object({
    namespace: liveSlug,
    space: z.string().optional(),
    goals: z.literal("all").optional(),
  }),
  answer: doneLately,
  surface: "figures",
  caller: "web_session",
});

const count = z.number().int().nonnegative();

const returnedPoint = z.object({
  checks_failed: count,
  results_returned: count,
  results_declined: count,
  tasks_failed: count,
});

export const getReturnedFailed = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/figures/returned-failed",
  input: z.object({
    namespace: liveSlug,
    space_id: z.uuid(),
    cursor: z.string().optional(),
  }),
  answer: z.object({
    version: z.string(),
    items: z.array(
      z.object({
        refs: z.array(z.object({ id: z.uuid(), name: z.string() })),
        points: z.tuple([returnedPoint, returnedPoint]),
        reasons: z.array(z.object({ code: z.string(), count })),
      }),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "returned_failed",
  caller: "web_session",
});
