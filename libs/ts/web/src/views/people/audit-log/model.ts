import type { AuditIdentity } from "@lorebay/ui/audit-row";
import type { DateRangeValue } from "@lorebay/ui/date-picker";
import { initials, peopleText } from "../members/model";

/** A removed person whose name was erased has an empty `name`. */
export type AuditPerson = { id: string; name: string; former?: boolean };
export type AuditAgent = {
  id: string;
  name: string;
  sponsor: AuditPerson;
  harness?: string;
};
export type AuditActorRecord =
  | { kind: "person"; person: AuditPerson }
  | { kind: "agent"; agent: AuditAgent }
  | { kind: "token"; person: AuditPerson; token: { id: string; name: string } }
  | { kind: "lorebay" };
export type AuditTarget = (
  | { kind: "person"; person: AuditPerson }
  | { kind: "agent"; agent: AuditAgent }
  /** `harness` is set where the label is an agent's name. */
  | { kind: "object"; label: string; harness?: string }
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

const format: Intl.DateTimeFormatOptions = {
  month: "short",
  day: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
  timeZone: "UTC",
};
const date = new Intl.DateTimeFormat("en-US", format);
const datedYear = new Intl.DateTimeFormat("en-US", {
  ...format,
  year: "numeric",
});

/** Names the year when it isn't `today`'s. */
export function auditDate(at: string, today: string) {
  const time = Date.parse(at);
  if (!Number.isFinite(time)) return "—";
  const sameYear =
    new Date(time).getUTCFullYear() === new Date(today).getUTCFullYear();
  return (sameYear ? date : datedYear).format(time);
}

function personName({ name, former }: AuditPerson) {
  if (!name) return "Former member";
  return peopleText(name) + (former ? ", former member" : "");
}

function agentLetter(name: string) {
  return Array.from(name.trim())[0] ?? "";
}

function agentName({ name, sponsor }: AuditAgent) {
  return `${peopleText(name)} for ${personName(sponsor)}`;
}

function actorPerson(actor: AuditActorRecord) {
  switch (actor.kind) {
    case "person":
    case "token":
      return actor.person;
    case "agent":
      return actor.agent.sponsor;
    case "lorebay":
      return undefined;
  }
}

export function auditActor(actor: AuditActorRecord): AuditIdentity {
  switch (actor.kind) {
    case "person":
      return {
        name: personName(actor.person),
        initials: initials(actor.person.name),
        former: actor.person.former,
      };
    case "agent":
      return {
        name: peopleText(actor.agent.name),
        initials: agentLetter(actor.agent.name),
        agent: true,
        harness: actor.agent.harness && peopleText(actor.agent.harness),
        actorNote: ` for ${personName(actor.agent.sponsor)}`,
      };
    case "token":
      return {
        name: personName(actor.person),
        initials: initials(actor.person.name),
        former: actor.person.former,
        actorNote: ` via token ${peopleText(actor.token.name)}`,
      };
    case "lorebay":
      return { name: "Lorebay", initials: "L", system: true };
  }
}

export function auditTarget(target: AuditTarget) {
  switch (target.kind) {
    case "person":
      return personName(target.person);
    case "agent":
      return agentName(target.agent);
    case "object":
      return peopleText(target.label);
  }
}

export function auditChoices(events: readonly AuditEvent[]) {
  const people = new Map<string, string>();
  const kinds = new Map<string, string>();
  for (const event of events) {
    const person = actorPerson(event.actor);
    if (person && !people.has(person.id))
      people.set(person.id, personName(person));
    if (!kinds.has(event.kind)) kinds.set(event.kind, peopleText(event.action));
  }
  const choices = (labels: ReadonlyMap<string, string>) =>
    Array.from(labels, ([value, label]) => ({ value, label })).sort((a, b) =>
      a.label.localeCompare(b.label),
    );
  return { who: choices(people), what: choices(kinds) };
}

export function newestAuditEvents(events: readonly AuditEvent[]) {
  return [...events].sort(
    (a, b) => Date.parse(b.occurred_at) - Date.parse(a.occurred_at),
  );
}
