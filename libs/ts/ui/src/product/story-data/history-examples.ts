import { world } from "./world";

export const policyErasure = {
  version: 2,
  originalAuthor: "Miles Carter",
  originalDay: "Oct 24",
  actor: world.me.name,
  date: { label: "Nov 19", dateTime: "2026-11-19" },
  reason: "old drafts",
} as const;

export const policyVersions = [
  {
    version: 4,
    day: "Nov 20",
    author: "Harbor",
    where: "on the web",
    approver: world.me.name,
    current: true,
  },
  {
    version: 3,
    day: "Nov 12",
    author: "Miles Carter",
    where: "on the step-up page, opened from Claude Code",
    approver: "Dana Brooks",
  },
  {
    version: policyErasure.version,
    day: policyErasure.date.label,
    author: policyErasure.actor,
    where: policyErasure.reason,
    erased: true,
  },
  { version: 1, day: "Oct 2", author: "Miles Carter", where: "saved directly" },
] as const;

export const policyHistoryContext = { sponsor: world.me.name, taskKey: "T-41" };

export const invoiceHistory = {
  currentAt: "2026-11-20T09:40",
  currentTime: "9:40 AM",
  priorDay: "Nov 19",
  priorSize: "180 KB",
  erased: {
    author: "Dana Brooks",
    date: { label: "Nov 19", dateTime: "2026-11-19" },
    reason: "too large",
  },
} as const;
