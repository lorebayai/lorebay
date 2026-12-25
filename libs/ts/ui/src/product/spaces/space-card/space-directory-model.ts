import { formats } from "../../../format";

export const healthOrder = [
  "off-track",
  "blocked",
  "at-risk",
  "update-missing",
  "on-track",
  "proposed",
] as const;
export type Health = (typeof healthOrder)[number];
export const healthWords: Record<Health, string> = {
  "off-track": "Off track",
  blocked: "Blocked",
  "at-risk": "At risk",
  "update-missing": "Update missing",
  "on-track": "On track",
  proposed: "Proposed",
};
export const attention: readonly Health[] = [
  "off-track",
  "blocked",
  "at-risk",
  "update-missing",
];
export const number = new Intl.NumberFormat("en-US");
export const count = (value: number, one: string, many = one + "s") =>
  `${number.format(value)} ${value === 1 ? one : many}`;

export interface DirectorySpace {
  id: string;
  href: string;
  name: string;
  icon: string;
  tint: 1 | 2 | 3;
  about?: string;
  visibility: "Open" | "Private";
  archived?: { by: string; date: string };
  joined: boolean;
  joinable?: boolean;
  people?: number;
  agents?: number;
  faces?: readonly string[];
  goals: readonly Health[];
  goalCount?: number;
  entries?: number;
  waiting: number;
  changed: boolean;
}

export function healthCounts(goals: readonly Health[]) {
  return healthOrder
    .map((health) => ({
      health,
      total: goals.filter((goal) => goal === health).length,
    }))
    .filter(({ total }) => total > 0);
}

const defaultCompare = formats("en").compare;

export function byAttention(
  first: DirectorySpace,
  second: DirectorySpace,
  compare: (a: string, b: string) => number = defaultCompare,
) {
  for (const health of attention) {
    const difference =
      second.goals.filter((goal) => goal === health).length -
      first.goals.filter((goal) => goal === health).length;
    if (difference) return difference;
  }
  return compare(first.name, second.name);
}
