"use client";

import { z } from "zod";

const approvalResume = z.object({
  action: z.literal("approveInboxRequest"),
  key: z.uuidv7(),
  viewerId: z.string().min(1),
  namespaceId: z.uuidv7(),
  request: z.object({
    id: z.uuidv7(),
    space: z.object({ id: z.uuidv7(), slug: z.string().min(1) }).nullable(),
  }),
  targetId: z.string().min(1),
  bound: z.record(z.string(), z.unknown()),
  made: z.number(),
  sent: z.boolean().optional(),
});
export type InboxApprovalResume = z.output<typeof approvalResume>;

export function isInboxApprovalResume(
  raw: unknown,
  key: string,
): raw is InboxApprovalResume {
  const parsed = approvalResume.safeParse(raw);
  return parsed.success && parsed.data.key === key;
}
