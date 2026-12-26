import type { Translate } from "@lorebay/ui/messages";

export const healthKeys = {
  "Off track": "web.goalPages.words.healthOffTrack",
  "Blocked goal": "web.goalPages.words.healthBlockedGoal",
  "At risk": "web.goalPages.words.healthAtRisk",
  "Update missing": "web.goalPages.words.healthUpdateMissing",
  "On track": "web.goalPages.words.healthOnTrack",
  Proposed: "web.goalPages.words.healthProposed",
  Achieved: "web.goalPages.words.healthAchieved",
  Dropped: "web.goalPages.words.healthDropped",
} as const;

export function healthLabel(t: Translate, status: string): string {
  if (Object.hasOwn(healthKeys, status))
    return t(healthKeys[status as keyof typeof healthKeys]);
  return status;
}

export function shortName(name: string): string {
  const trimmed = name.trim();
  if (!/^[\p{Script=Latin}\s'’.-]+$/u.test(trimmed)) return name;
  return trimmed.split(/\s+/u)[0] ?? name;
}

const periodCodes = new Map([
  ["day", "day"],
  ["week", "week"],
  ["two weeks", "two_weeks"],
  ["month", "month"],
]);

export function periodCode(period?: string) {
  if (!period) return "none";
  return periodCodes.get(period) ?? "other";
}
