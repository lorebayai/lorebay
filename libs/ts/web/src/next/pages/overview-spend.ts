import type { AgentSpendDay, AgentSpendRecord } from "@lorebay/ui/agent-spend";
import { formats } from "@lorebay/ui/format";
import "server-only";

import { agentName } from "../../agent-name";
import { getAgentSpend, type AgentSpendFigure } from "../../api/figures";
import { call } from "../../server/caller";
import { spaceActor } from "./files-data";
import { agePast } from "./home-data";
import type { OverviewContext } from "./overview-data";

export type OverviewSpendRecord = AgentSpendRecord & {
  sponsorId: string;
  latestGoalId: string;
  line?: string;
};

export type OverviewSpendAnswer = {
  days: AgentSpendDay[];
  records: OverviewSpendRecord[];
};

const knownBases = new Set(["metered", "estimated", "subscription_share"]);

function spendBasis(bases: readonly string[]) {
  const only = bases.length === 1 ? bases[0] : undefined;
  return only && knownBases.has(only)
    ? (only as "metered" | "estimated" | "subscription_share")
    : ("mixed" as const);
}

async function readSpendPages(
  read: (cursor?: string) => Promise<AgentSpendFigure>,
) {
  const first = await read();
  const items = [...first.items];
  let cursor = first.next_cursor;
  while (cursor !== null) {
    const next = await read(cursor);
    if (
      next.window.start !== first.window.start ||
      next.window.time_zone !== first.window.time_zone
    )
      return null;
    items.push(...next.items);
    cursor = next.next_cursor;
  }
  return { window: first.window, items };
}

export async function readSpend(
  ctx: OverviewContext,
): Promise<OverviewSpendAnswer> {
  const read = (cursor?: string) =>
    call(getAgentSpend, {
      namespace: ctx.namespaceId,
      space_id: ctx.space.id,
      cursor,
    });
  const result = (await readSpendPages(read)) ?? (await readSpendPages(read));
  if (result === null)
    throw new Error("Agent spend window changed during both reads");
  const sample = result.items.find((item) => item.points.length > 0);
  if (!sample) return { days: [], records: [] };
  const format = formats(ctx.locale, result.window.time_zone);
  const days = sample.points.map(({ start }) => ({
    id: format.isoDay(start),
    label: format.monthDay(start),
  }));
  const endpoint = (iso: string) => ({
    dayId: format.isoDay(iso),
    label: format.dateTime(iso, {
      weekday: "short",
      hour: "numeric",
      minute: "2-digit",
    }),
  });
  const records = result.items.map((item): OverviewSpendRecord => {
    const [ref] = item.refs;
    const key = item.unit.trim().toLowerCase();
    const unit = key === "usd" ? undefined : item.unit;
    const { letter, tone } = spaceActor(ref.name);
    const name = agentName(ctx.t, ref.name, item.sponsor, ctx.readerPersonId);
    const minutes = agePast(item.latest.as_of, ctx.nowMs);
    const age = format.age(minutes);
    const base = {
      id: `${ref.id}:${key}`,
      agentId: ref.id,
      unit,
      asOf: item.latest.as_of,
      spaceId: ctx.space.id,
      sponsorId: item.sponsor.id,
      latestGoalId: item.latest.goal.id,
      line: item.lines[0],
      agent: { name, letter, tone },
      dailyAmounts: Object.fromEntries(
        item.points.slice(0, -1).map((p) => [format.isoDay(p.start), p.amount]),
      ),
      incompleteDayIds: item.points
        .filter((p) => p.incomplete)
        .map((p) => format.isoDay(p.start)),
      knownIntervals: item.intervals.map((interval, i) => ({
        id: `${interval.from}-${interval.to}-${String(i)}`,
        amount: interval.amount,
        from: endpoint(interval.from),
        to: endpoint(interval.to),
      })),
    };
    return item.reporting
      ? {
          ...base,
          reportAgeMinutes: minutes,
          todayAmount: item.points.at(-1)?.amount ?? 0,
          report: {
            kind: "reported",
            amountPeriod: "cumulative",
            amount: item.total.amount,
            unit,
            age,
            basis: spendBasis(item.total.bases),
            goal: item.latest.goal.name,
          },
        }
      : {
          ...base,
          report: {
            kind: "stopped",
            lastReported: format.monthDay(item.latest.as_of),
            age,
          },
          lastReportedDayId: format.isoDay(item.latest.as_of),
        };
  });
  return { days, records };
}
