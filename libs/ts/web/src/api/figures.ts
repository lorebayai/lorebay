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

const ownReturnedPoint = z.object({
  checks_failed: count,
  results_returned: count,
  results_declined: count,
  tasks_failed: count,
  tasks_canceled: count,
});

export const getOwnReturnedFailed = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/figures/returned-failed",
  input: z.object({
    namespace: liveSlug,
    cursor: z.string().optional(),
  }),
  answer: z.object({
    version: z.string(),
    subject: z.object({
      kind: z.literal("reader"),
      id: z.uuid(),
    }),
    items: z.array(
      z.object({
        refs: z.array(z.object({ id: z.uuid(), name: z.string() })),
        points: z.array(ownReturnedPoint).min(1).max(2),
      }),
    ),
    next_cursor: z.string().nullable(),
  }),
  surface: "returned_failed",
  caller: "web_session",
});

const spendRef = z.object({ id: z.uuid(), name: z.string() });
const spendPoint = z.object({
  start: z.string(),
  amount: z.number(),
  incomplete: z.boolean(),
});
const spendInterval = z.object({
  amount: z.number(),
  from: z.string(),
  to: z.string(),
});

const agentSpendAnswer = z.object({
  subject: spendRef,
  window: z.object({
    start: z.string(),
    end: z.string(),
    time_zone: z.string(),
  }),
  items: z.array(
    z.object({
      refs: z.tuple([spendRef]),
      unit: z.string(),
      sponsor: spendRef.extend({ former: z.boolean().optional() }),
      points: z.array(spendPoint),
      intervals: z.array(spendInterval),
      latest: z.object({
        amount: z.number(),
        basis: z.string(),
        as_of: z.string(),
        goal: spendRef,
      }),
      total: z.object({ amount: z.number(), bases: z.array(z.string()) }),
      reporting: z.boolean(),
    }),
  ),
  next_cursor: z.string().nullable(),
});

export type AgentSpendFigure = z.output<typeof agentSpendAnswer>;

export const getAgentSpend = endpoint({
  method: "GET",
  path: "/v1/namespaces/{namespace}/figures/agent-spend",
  input: z.object({
    namespace: liveSlug,
    space_id: z.uuid(),
    cursor: z.string().optional(),
  }),
  answer: agentSpendAnswer,
  surface: "figures",
  caller: "web_session",
});
