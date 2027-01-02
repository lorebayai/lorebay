import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { GoalHistory } from "../../api/goals";
import type { GoalHistoryChapter } from "../../views/spaces/goals/goal-page/goal-history-view";

const eventsThatNameTheActor = new Set([
  "terms_version",
  "approved_again",
  "reopened",
  "pursuit_started",
  "pursuit_ended",
  "check_changed",
  "offered",
  "owner_changed",
  "offer_declined",
  "achieved",
  "dropped",
  "returned_to_proposed",
]);

export function projectGoalHistory(
  t: Translate,
  items: GoalHistory["items"],
  locale: string,
  timeZone: string,
  { hasMore, liveHref }: { hasMore: boolean; liveHref?: string },
) {
  const fmt = formats(locale, timeZone);
  const groups = new Map<
    string,
    { month: string; chapters: GoalHistoryChapter[] }
  >();
  const count = (n: number) =>
    t("web.goalPages.history.chapterCount", { count: n });
  for (const item of items) {
    const month = fmt.isoDay(item.starts_at).slice(0, 7);
    const group = groups.get(month) ?? {
      month: fmt.dateTime(item.starts_at, { month: "long", year: "numeric" }),
      chapters: [],
    };
    const href = liveHref ? `${liveHref}?at=${String(item.number)}` : "";
    group.chapters.push({
      id: String(item.number),
      dates: item.dates,
      title: item.name,
      summary: fmt.list(
        [
          item.events.some(({ kind }) => kind === "plan_revision")
            ? item.plan_change
            : "",
          ...item.spend.map(({ amount, unit }) =>
            t("web.goalPages.history.amount", {
              amount: fmt.number(amount),
              unit,
            }),
          ),
        ].filter(Boolean),
        "dot",
      ),
      live: item.state === "live",
      hasFailure: item.has_failure,
      href,
      events: item.events.map((event) => ({
        id: `${event.kind}:${event.id}`,
        time: fmt.dateTime(event.at, {
          month: "short",
          day: "numeric",
          hour: "numeric",
          minute: "numeric",
        }),
        actor: {
          kind: "text",
          name:
            eventsThatNameTheActor.has(event.kind) ||
            (event.kind === "unblocked" &&
              event.words.startsWith(`Block answered by ${event.by}:`))
              ? ""
              : event.by,
        },
        text: event.kind === "terms_version" ? "" : event.words,
        terms: event.kind === "terms_version" ? event.words : undefined,
        href: "",
      })),
    });
    groups.set(month, group);
  }
  const [latest, ...earlier] = groups.values();
  return {
    count: hasMore ? undefined : count(items.length),
    recent: latest?.chapters ?? [],
    earlier: earlier.map((group, index) => ({
      ...group,
      label:
        hasMore && index === earlier.length - 1
          ? undefined
          : count(group.chapters.length),
    })),
  };
}
