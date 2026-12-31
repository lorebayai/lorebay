import type { Translate } from "@lorebay/ui/messages";

type Reading<T> =
  { state: "ready"; value: T } | { state: "loading" | "stale" | "failed" };

type Goal = {
  key: string;
  name: string;
  space: string;
  state: string;
  href?: string;
};

export type GoalHealth = "off" | "risk" | "on";

export type SentenceClause =
  | { kind: "waiting" | "changes"; count: number; href?: string }
  | { kind: "goals"; status: GoalHealth; count: number; href?: string }
  | {
      kind: "goal";
      goal: Goal;
      status: GoalHealth;
      text: string;
      href?: string;
    };

export type HomeSentence = {
  greeting:
    | { kind: "noSpace" }
    | { kind: "none" }
    | { kind: "waitingEmpty"; name: string }
    | { kind: "hello"; name: string };
  clauses: SentenceClause[];
};

type HomeReading = {
  name: string;
  loading?: boolean;
  noSpace?: boolean;
  firstVisit?: boolean;
  attention:
    | { kind: "waiting"; count: Reading<number> }
    | { kind: "changes"; count: Reading<number> };
  goals: Reading<readonly Goal[]>;
  links: Partial<Record<"waiting" | "changes" | "goals", string>>;
};

const graphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

function shortName(name: string) {
  const limit = 26;
  const graphemes = Array.from(
    graphemeSegmenter.segment(name),
    ({ segment }) => segment,
  );
  if (graphemes.length <= limit) return name;
  const prefix = graphemes.slice(0, limit + 1).join("");
  const boundary = prefix.search(/\s+\S*$/u);
  return `${(boundary > 0 ? prefix.slice(0, boundary) : graphemes.slice(0, limit).join("")).trimEnd()}…`;
}

export function homeSentence(
  t: Translate,
  { name, loading, noSpace, firstVisit, attention, goals, links }: HomeReading,
): HomeSentence {
  if (noSpace) return { greeting: { kind: "noSpace" }, clauses: [] };
  let greeting: HomeSentence["greeting"] = { kind: "hello", name };
  const clauses: SentenceClause[] = [];
  if (loading) return { greeting, clauses };

  if (attention.count.state === "ready") {
    const count = attention.count.value;
    if (attention.kind === "changes" && count > 0) {
      greeting = firstVisit ? { kind: "hello", name } : { kind: "none" };
      clauses.push({ kind: "changes", href: links.changes, count });
    } else if (attention.kind === "waiting") {
      if (count > 0) {
        greeting = firstVisit ? { kind: "hello", name } : { kind: "none" };
        clauses.push({ kind: "waiting", href: links.waiting, count });
      } else {
        greeting = firstVisit
          ? { kind: "hello", name }
          : { kind: "waitingEmpty", name };
      }
    }
  }

  if (goals.state === "ready" && goals.value.length) {
    const off = goals.value.filter(({ state }) => state === "off");
    const risk = goals.value.filter(({ state }) => state === "risk");
    const on = goals.value.filter(({ state }) => state === "on");
    const affected = off.length ? off : risk.length ? risk : on;
    const status: GoalHealth = off.length ? "off" : risk.length ? "risk" : "on";
    if (status !== "on" || on.length === goals.value.length) {
      const [goal] = affected;
      if (affected.length === 1 && goal) {
        clauses.push({
          kind: "goal",
          goal,
          status,
          text: shortName(goal.name),
          href: goal.href,
        });
      } else {
        clauses.push({
          kind: "goals",
          href: links.goals,
          status,
          count: affected.length,
        });
      }
    }
  }
  return { greeting, clauses };
}
