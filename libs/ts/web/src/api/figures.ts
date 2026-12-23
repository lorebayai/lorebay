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
