import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { AuditIdentity } from "@lorebay/ui/audit-row";
import type { DateRangeValue } from "@lorebay/ui/date-picker";
import { agentName } from "../../../agent-name";
import { initials, peopleText } from "../members/model";

/** A removed person whose name was erased has an empty `name`. */
export type AuditPerson = { id: string; name: string; former?: boolean };
export type AuditAgent = {
  id: string;
  name: string;
  sponsor: AuditPerson;
  harness?: string;
};
export type AuditAgentTarget = Omit<AuditAgent, "sponsor"> & {
  sponsor?: AuditPerson;
};
export type AuditSpace = { id: string; slug?: string; name?: string };
export type AuditActorRecord =
  | { kind: "person"; person: AuditPerson }
  | { kind: "agent"; agent: AuditAgent }
  | { kind: "token"; person: AuditPerson; token: { id: string; name: string } }
  | { kind: "lorebay" }
  | { kind: "operator"; name: string; reason: string };
export type AuditTarget = (
  | { kind: "person"; person: AuditPerson }
  | { kind: "agent"; agent: AuditAgentTarget }
  /** `harness` is set where the label is an agent's name. */
  | {
      kind: "object";
      id?: string;
      key?: string;
      name?: string;
      label?: string;
      harness?: string;
    }
) & {
  /** The target's own page, linked only when the reader's frame allows the address. */
  href?: string;
};

/** A visible event with the action and current or historical record names prepared by the caller. */
export interface AuditEvent {
  event_id: string;
  occurred_at: string;
  kind: string;
  actor: AuditActorRecord;
  action: string;
  target?: AuditTarget;
  space?: AuditSpace;
}

export interface AuditFilters {
  person?: string;
  kind?: string;
  actor?: "people" | "agents";
  range?: DateRangeValue;
}

/** Counts supplied by the audit result after applying the current filters. */
export type AuditHidden = { events: number; private_spaces: number };
export type AuditFilterChoice = { value: string; label: string };
export type AuditDayGroup = {
  dayKey: string;
  heading: string;
  events: AuditEvent[];
};

/** Names the year when it isn't `today`'s. */
export function auditDate(
  t: Translate,
  at: string,
  today: string,
  format: Formats,
) {
  const time = Date.parse(at);
  if (!Number.isFinite(time)) return "—";
  return t("web.audit.identity.dateTime", {
    date: format.date(time, today),
    time: format.time(time),
  });
}

export function auditTime(at: string, format: Formats): string {
  const time = Date.parse(at);
  if (!Number.isFinite(time)) return "—";
  return format.time(time);
}

function previousIsoDay(isoDay: string): string {
  const [year, month, day] = isoDay.split("-").map(Number);
  return new Date(Date.UTC(year ?? 0, (month ?? 1) - 1, (day ?? 1) - 1))
    .toISOString()
    .slice(0, 10);
}

export function groupAuditEventsByDay(
  events: readonly AuditEvent[],
  today: string,
  format: Formats,
  t: Translate,
): AuditDayGroup[] {
  const yesterday = previousIsoDay(today);
  const groups = new Map<string, AuditDayGroup>();
  for (const event of events) {
    const time = Date.parse(event.occurred_at);
    const valid = Number.isFinite(time);
    const dayKey = valid ? format.isoDay(time) : "unknown";
    let group = groups.get(dayKey);
    if (!group) {
      const heading = !valid
        ? "—"
        : dayKey === today
          ? t("web.audit.auditLogView.today")
          : dayKey === yesterday
            ? t("web.audit.auditLogView.yesterday")
            : format.date(time, today);
      group = { dayKey, heading, events: [] };
      groups.set(dayKey, group);
    }
    group.events.push(event);
  }
  return [...groups.values()];
}

const isolate = (t: Translate, value: string) =>
  `\u2068${peopleText(t, value)}\u2069`;

export function personName(t: Translate, { name, former }: AuditPerson) {
  if (!name) return t("web.audit.identity.formerMember");
  return former
    ? t("web.audit.identity.namedFormerMember", { name: isolate(t, name) })
    : isolate(t, name);
}

function auditAgentName(
  t: Translate,
  agent: AuditAgentTarget,
  reader?: string,
) {
  const { sponsor } = agent;
  if (!sponsor) return isolate(t, agent.name);
  const name = agentName(
    t,
    peopleText(t, agent.name),
    { id: sponsor.id, name: sponsor.name },
    reader,
  );
  return sponsor.former || !sponsor.name
    ? t("web.audit.identity.formerSponsor", { name: isolate(t, name) })
    : name;
}

function actorPerson(actor: AuditActorRecord) {
  switch (actor.kind) {
    case "person":
    case "token":
      return actor.person;
    case "agent":
      return actor.agent.sponsor;
    case "lorebay":
    case "operator":
      return undefined;
  }
}

export function auditActor(
  t: Translate,
  actor: AuditActorRecord,
  reader?: string,
): AuditIdentity {
  switch (actor.kind) {
    case "person":
      return {
        name: personName(t, actor.person),
        initials: initials(actor.person.name),
        former: actor.person.former,
      };
    case "agent":
      return {
        name: auditAgentName(t, actor.agent, reader),
        initials: initials(actor.agent.name, 1),
        agent: true,
        harness: actor.agent.harness && peopleText(t, actor.agent.harness),
      };
    case "token":
      return {
        name: personName(t, actor.person),
        initials: initials(actor.person.name),
        former: actor.person.former,
      };
    case "lorebay":
      return { name: t("brand"), initials: "L", system: true };
    case "operator":
      return {
        name: t("web.audit.identity.operatorActor", {
          name: isolate(t, actor.name),
          reason: isolate(t, actor.reason),
        }),
        initials: initials(actor.name),
        system: true,
      };
  }
}

export function auditActorSentenceName(
  t: Translate,
  actor: AuditActorRecord,
): string {
  switch (actor.kind) {
    case "person":
    case "token":
      return actor.person.name
        ? isolate(t, actor.person.name)
        : t("web.audit.identity.formerMember");
    case "agent":
      return isolate(t, actor.agent.name);
    case "lorebay":
      return t("brand");
    case "operator":
      return t("web.audit.identity.operatorActor", {
        name: isolate(t, actor.name),
        reason: isolate(t, actor.reason),
      });
  }
}

export function auditActorText(t: Translate, actor: AuditActorRecord) {
  switch (actor.kind) {
    case "token":
      return t("web.audit.identity.tokenActor", {
        name: personName(t, actor.person),
        token: isolate(t, actor.token.name),
      });
    default:
      return auditActor(t, actor).name;
  }
}

export function auditTarget(
  t: Translate,
  target: AuditTarget,
  reader?: string,
) {
  switch (target.kind) {
    case "person":
      return personName(t, target.person);
    case "agent":
      return auditAgentName(t, target.agent, reader);
    case "object": {
      const text = target.label ?? target.name;
      return text ? isolate(t, text) : "";
    }
  }
}

export function auditTargetSentenceName(
  t: Translate,
  target: AuditTarget,
): string | undefined {
  switch (target.kind) {
    case "person":
      return target.person.name
        ? isolate(t, target.person.name)
        : t("web.audit.identity.formerMember");
    case "agent":
      return isolate(t, target.agent.name);
    case "object": {
      const text = target.label ?? target.name;
      return text ? isolate(t, text) : undefined;
    }
  }
}

export function auditChoices(
  t: Translate,
  events: readonly AuditEvent[],
  compare: (a: string, b: string) => number,
) {
  const people = new Map<string, string>();
  const kinds = new Map<string, string>();
  for (const event of events) {
    const person = actorPerson(event.actor);
    if (person && !people.has(person.id))
      people.set(person.id, personName(t, person));
    if (!kinds.has(event.kind))
      kinds.set(event.kind, peopleText(t, event.action));
  }
  const choices = (labels: ReadonlyMap<string, string>) =>
    Array.from(labels, ([value, label]) => ({ value, label })).sort((a, b) =>
      compare(a.label, b.label),
    );
  return { who: choices(people), what: choices(kinds) };
}

export function newestAuditEvents(events: readonly AuditEvent[]) {
  return [...events].sort(
    (a, b) => Date.parse(b.occurred_at) - Date.parse(a.occurred_at),
  );
}
