import { z } from "zod";

export const reviewEvidence = z.object({
  label: z.string(),
  href: z.string().nullable(),
  attached: z.string().nullable(),
});

const check = z.object({
  key: z.string().min(1),
  wording: z.string(),
  state_line: z.string(),
  source: z.string(),
});

const goalCheck = z.discriminatedUnion("state", [
  check.extend({
    state: z.literal("passed"),
    corroboration: z.string().optional(),
    evidence: z.array(reviewEvidence),
  }),
  check.extend({
    state: z.literal("claimed_pass"),
    evidence: z.tuple([reviewEvidence], reviewEvidence),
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
  spend: z.array(z.string()),
});

export const goalConfirmationPreview = z.tuple([goalConfirmation]);

export type GoalConfirmation = z.output<typeof goalConfirmation>;
export type ReviewEvidence = z.output<typeof reviewEvidence>;
