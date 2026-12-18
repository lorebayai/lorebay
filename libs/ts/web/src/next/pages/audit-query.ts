import {
  rangePresets,
  type DateRangePreset,
  type DateRangeValue,
} from "@lorebay/ui/date-picker";
import type { AuditFilters } from "../../views/people/audit-log/model";
import { oneOf, pageNumber, words, type Search } from "./query-values";

const maxAuditPage = 100;
const isoDayPattern = /^(\d{4})-(\d{2})-(\d{2})$/u;
const activePresets = [
  "last-7-days",
  "last-30-days",
  "last-90-days",
  "this-month",
] as const;
const allPresets = [...activePresets, "all-time"] as const;
const actorValues = ["people", "agents"] as const;

export type AuditQuery = {
  person?: string;
  kind?: string;
  actor?: "people" | "agents";
  range?: DateRangePreset;
  from?: string;
  to?: string;
  page: number;
};

function trimmedWord(value: Search[string]): string | undefined {
  const cleaned = words(value)?.trim();
  return cleaned || undefined;
}

function isoDay(value: Search[string]): string | undefined {
  if (typeof value !== "string") return undefined;
  const match = isoDayPattern.exec(value);
  if (!match) return undefined;
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const check = new Date(Date.UTC(year, month - 1, day));
  if (
    check.getUTCFullYear() !== year ||
    check.getUTCMonth() !== month - 1 ||
    check.getUTCDate() !== day
  )
    return undefined;
  return value;
}

function presetStart(
  preset: DateRangePreset,
  today: string,
): string | null | undefined {
  return rangePresets(today).find(([key]) => key === preset)?.[2];
}

export function auditQuery(search: Search): AuditQuery {
  const preset = oneOf(search.range, allPresets);
  const range = preset === "all-time" ? undefined : preset;
  let from = preset ? undefined : isoDay(search.from);
  let to = preset ? undefined : isoDay(search.to);
  if (from && to && from > to) {
    from = undefined;
    to = undefined;
  }
  const page = pageNumber(search.page);
  return {
    person: trimmedWord(search.person),
    kind: trimmedWord(search.kind),
    actor: oneOf(search.actor, actorValues),
    range,
    from,
    to,
    page: page <= maxAuditPage ? page : 1,
  };
}

export function auditSearch({
  person,
  kind,
  actor,
  range,
  from,
  to,
  page,
}: AuditQuery): URLSearchParams {
  const params = new URLSearchParams();
  if (person !== undefined) params.set("person", person);
  if (kind !== undefined) params.set("kind", kind);
  if (actor !== undefined) params.set("actor", actor);
  if (range && range !== "all-time") {
    params.set("range", range);
  } else {
    if (from !== undefined) params.set("from", from);
    if (to !== undefined) params.set("to", to);
  }
  if (page > 1) params.set("page", String(page));
  return params;
}

export function auditInput(
  query: AuditQuery,
  today: string,
): {
  person?: string;
  kind?: string[];
  actor?: "people" | "agents";
  from?: string;
  to?: string;
} {
  let fromDay = query.from;
  let toDay = query.to;
  if (query.range) {
    if (query.range === "all-time") {
      fromDay = undefined;
      toDay = undefined;
    } else {
      fromDay = presetStart(query.range, today) ?? undefined;
      toDay = today;
    }
  } else if (fromDay && fromDay > (toDay ?? today)) {
    fromDay = undefined;
    toDay = undefined;
  }
  return {
    ...(query.person !== undefined ? { person: query.person } : {}),
    ...(query.kind !== undefined ? { kind: [query.kind] } : {}),
    ...(query.actor !== undefined ? { actor: query.actor } : {}),
    ...(fromDay !== undefined ? { from: `${fromDay}T00:00:00.000Z` } : {}),
    ...(toDay !== undefined ? { to: `${toDay}T23:59:59.999Z` } : {}),
  };
}

export function auditFilters(query: AuditQuery, today: string): AuditFilters {
  let range: DateRangeValue | undefined;
  if (query.range && query.range !== "all-time") {
    const start = presetStart(query.range, today);
    if (start !== undefined) {
      range = { from: start, to: today, preset: query.range };
    }
  } else if (query.from !== undefined || query.to !== undefined) {
    const to = query.to ?? today;
    if (!query.from || query.from <= to) {
      range = { from: query.from ?? null, to };
    }
  }
  return {
    ...(query.person !== undefined ? { person: query.person } : {}),
    ...(query.kind !== undefined ? { kind: query.kind } : {}),
    ...(query.actor !== undefined ? { actor: query.actor } : {}),
    ...(range !== undefined ? { range } : {}),
  };
}

export function auditChange(filters: AuditFilters): Partial<AuditQuery> {
  let range: DateRangePreset | undefined;
  let from: string | undefined;
  let to: string | undefined;
  if (filters.range && filters.range.preset !== "all-time") {
    if (filters.range.preset) {
      range = filters.range.preset;
    } else {
      from = filters.range.from ?? undefined;
      to = filters.range.to;
    }
  }
  return {
    person: trimmedWord(filters.person),
    kind: trimmedWord(filters.kind),
    actor: filters.actor,
    range,
    from,
    to,
  };
}
