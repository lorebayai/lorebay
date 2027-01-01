import { z } from "zod";

import { goalText } from "./decision-review";

const goalEvidence = z.object({
  label: z.string(),
  url: z.string().nullable(),
  attached: z.string().nullable(),
});

const check = z.object({
  key: z.string().min(1),
  wording: goalText,
  state_line: z.string(),
  source: z.string(),
});

const goalCheck = z.discriminatedUnion("state", [
  check.extend({
    state: z.literal("passed"),
    corroboration: z.string().optional(),
    evidence: z.array(goalEvidence),
  }),
  check.extend({
    state: z.literal("claimed_pass"),
    evidence: z.array(goalEvidence),
  }),
]);

export const goalConfirmation = z.object({
  revision: z.int().positive(),
  checks: z
    .array(goalCheck)
    .min(1)
    .refine(
      (checks) => new Set(checks.map(({ key }) => key)).size === checks.length,
    ),
  effects: z.array(z.string()),
  decision_effects: z
    .array(z.object({ kind: z.enum(["cancel", "other"]), words: z.string() }))
    .optional(),
  spend: z.array(z.string()),
});

export const goalConfirmationPreview = z.tuple([goalConfirmation]);

export type GoalConfirmation = z.output<typeof goalConfirmation>;
export type GoalEvidence = z.output<typeof goalEvidence>;
