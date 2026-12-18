import type { AuditItem } from "../../api/audit";
import type { Person } from "../../api/people";
import {
  allowedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import type {
  AuditActorRecord,
  AuditEvent,
  AuditPerson,
  AuditTarget,
} from "../../views/people/audit-log/model";
import { peopleHref } from "../../views/people/members/model";
import { auditAction } from "./audit-words";

function namedPerson(
  { id, name }: { id: string; name: string | null },
  people: ReadonlyMap<string, Person>,
): AuditPerson {
  if (name === null) return { id, name: "", former: true };
  return people.get(id)?.removed_at ? { id, name, former: true } : { id, name };
}

function projectActor(
  actor: AuditItem["actor"],
  people: ReadonlyMap<string, Person>,
): AuditActorRecord {
  switch (actor.kind) {
    case "person":
      return { kind: "person", person: namedPerson(actor.person, people) };
    case "agent":
      return {
        kind: "agent",
        agent: {
          id: actor.agent.id,
          name: actor.agent.name ?? "Removed agent",
          sponsor: namedPerson(actor.sponsor, people),
        },
      };
    case "token":
      return {
        kind: "token",
        person: namedPerson(actor.person, people),
        token: {
          id: actor.token.id,
          name: actor.token.name ?? "removed token",
        },
      };
    case "lorebay":
      return { kind: "lorebay" };
  }
}

function projectTarget(
  item: AuditItem,
  {
    organization,
    navigation,
    webBase,
    people,
  }: {
    organization: string;
    navigation: RouteNavigation;
    webBase: string;
    people: ReadonlyMap<string, Person>;
  },
): AuditTarget | undefined {
  if (item.kind === "audit_log.exported") {
    return { kind: "object", label: "CSV" };
  }
  const { target, space } = item;
  if (!target) return undefined;

  const nav: RouteNavigation = {
    ...navigation,
    namespace: navigation.namespace ?? organization,
  };
  if (target.kind === "person") {
    const member = people.get(target.id);
    // A removed person's username may belong to another active person now; the member route resolves by username.
    const memberHref =
      member && !member.removed_at
        ? peopleHref(
            "member",
            { namespace: organization, username: member.username },
            { ...nav, webBase },
          )
        : undefined;
    const href = memberHref
      ? allowedRouteHref(webBase, nav, memberHref)
      : undefined;
    return {
      kind: "person",
      person: namedPerson({ id: target.id, name: target.name ?? null }, people),
      ...(href ? { href } : {}),
    };
  }

  const key = target.key || undefined;
  const name = target.name || undefined;
  const label =
    key && name
      ? `${key} ${name}`
      : (name ??
        key ??
        (target.kind === "agent" ? "Removed agent" : space?.name || undefined));
  if (!label) return undefined;

  const href = target.short_link
    ? allowedRouteHref(webBase, nav, target.short_link)
    : undefined;
  return {
    kind: "object",
    label,
    ...(href ? { href } : {}),
  };
}

export function auditEvent(
  item: AuditItem,
  context: {
    organization: string;
    navigation: RouteNavigation;
    webBase: string;
    people: ReadonlyMap<string, Person>;
  },
): AuditEvent {
  return {
    event_id: item.event_id,
    occurred_at: item.occurred_at,
    kind: item.kind,
    actor: projectActor(item.actor, context.people),
    action: auditAction(item.kind),
    target: projectTarget(item, context),
  };
}
