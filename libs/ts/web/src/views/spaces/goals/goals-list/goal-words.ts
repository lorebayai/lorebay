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
