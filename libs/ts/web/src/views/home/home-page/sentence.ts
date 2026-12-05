export type Reading<T> =
  { state: "ready"; value: T } | { state: "loading" | "stale" | "failed" };

type Goal = {
  key: string;
  name: string;
  space: string;
  state: string;
  href?: string;
};

export type Clause =
  | { kind: "waiting" | "changes" | "goals"; text: string; href?: string }
  | { kind: "goal"; goal: Goal; status: string; text: string; href?: string };

type HomeReading = {
  name: string;
  loading?: boolean;
  noSpace?: boolean;
  attention:
    | { kind: "waiting"; count: Reading<number> }
    | { kind: "changes"; count: Reading<number> };
  goals: Reading<readonly Goal[]>;
  links: Partial<Record<"waiting" | "changes" | "goals", string>>;
};

const numbers = [
  "zero",
  "one",
  "two",
  "three",
  "four",
  "five",
  "six",
  "seven",
  "eight",
  "nine",
];

function countWord(count: number) {
  return numbers[count] ?? String(count);
}

function shortName(name: string) {
  const limit = 26;
  const characters = Array.from(name);
  if (characters.length <= limit) return name;
  const prefix = characters.slice(0, limit + 1).join("");
  const boundary = prefix.search(/\s+\S*$/u);
  return boundary > 0 ? `${prefix.slice(0, boundary)}…` : "This goal";
}

export function homeSentence({
  name,
  loading,
  noSpace,
  attention,
  goals,
  links,
}: HomeReading) {
  if (noSpace) return { greeting: "You’re in no spaces yet", clauses: [] };
  const greeting = `Good morning, ${name}.`;
  const clauses: Clause[] = [];
  if (loading) return { greeting, clauses };

  if (attention.count.state === "ready") {
    const count = attention.count.value;
    if (attention.kind === "changes" && count > 0) {
      clauses.push({
        kind: "changes",
        href: links.changes,
        text: `${String(count)} ${count === 1 ? "change" : "changes"} since you looked`,
      });
    } else if (attention.kind === "waiting") {
      const amount = countWord(count);
      clauses.push({
        kind: "waiting",
        href: links.waiting,
        text:
          count === 0
            ? "Nothing needs you"
            : `${amount.charAt(0).toUpperCase()}${amount.slice(1)} ${count === 1 ? "thing needs" : "things need"} you`,
      });
    }
  }

  if (goals.state === "ready" && goals.value.length) {
    const off = goals.value.filter(({ state }) => state === "off");
    const risk = goals.value.filter(({ state }) => state === "risk");
    const on = goals.value.filter(({ state }) => state === "on");
    const affected = off.length ? off : risk.length ? risk : on;
    const status = off.length
      ? "off track"
      : risk.length
        ? "at risk"
        : "on track";
    if (status !== "on track" || on.length === goals.value.length) {
      const [goal] = affected;
      if (affected.length === 1 && goal) {
        const name = shortName(goal.name);
        clauses.push({
          kind: "goal",
          goal,
          status,
          text: name,
          href: goal.href,
        });
      } else {
        clauses.push({
          kind: "goals",
          href: links.goals,
          text:
            status === "on track"
              ? "your goals are on track"
              : `${countWord(affected.length)} goals are ${status}`,
        });
      }
    }
  }
  return { greeting, clauses };
}
