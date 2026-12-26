import type { Translate } from "@lorebay/ui/messages";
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

function namedPerson({
  id,
  name,
  former,
}: {
  id: string;
  name: string | null;
  former?: boolean;
}): AuditPerson {
  if (name === null) return { id, name: "", former: true };
  return former ? { id, name, former } : { id, name };
}

function projectActor(
  t: Translate,
  actor: AuditItem["actor"],
): AuditActorRecord {
  switch (actor.kind) {
    case "person":
      return { kind: "person", person: namedPerson(actor.person) };
    case "agent":
      return {
        kind: "agent",
        agent: {
          id: actor.agent.id,
          name: actor.agent.name ?? t("web.audit.projection.removedAgent"),
          sponsor: namedPerson(actor.sponsor),
          harness: actor.agent.vendor?.name,
        },
      };
    case "token":
      return {
        kind: "token",
        person: namedPerson(actor.person),
        token: {
          id: actor.token.id,
          name: actor.token.name ?? t("web.audit.projection.removedToken"),
        },
      };
    case "lorebay":
      return { kind: "lorebay" };
  }
}

function projectTarget(
  t: Translate,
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
    return { kind: "object", label: t("web.audit.projection.csv") };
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
      person: namedPerson({
        id: target.id,
        name: target.name ?? null,
        former: target.former,
      }),
      ...(href ? { href } : {}),
    };
  }

  const key = target.key || undefined;
  const name = target.name || undefined;
  const label =
    key && name
      ? t("web.audit.projection.keyAndName", {
          key: `\u2068${key}\u2069`,
          name: `\u2068${name}\u2069`,
        })
      : (name ??
        key ??
        (target.kind === "agent"
          ? t("web.audit.projection.removedAgent")
          : space?.name || undefined));
  if (!label) return undefined;

  const href = target.short_link
    ? allowedRouteHref(webBase, nav, target.short_link)
    : undefined;
  return {
    kind: "object",
    label,
    harness: target.vendor?.name,
    ...(href ? { href } : {}),
  };
}

export function auditEvent(
  t: Translate,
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
    actor: projectActor(t, item.actor),
    action: auditAction(t, item.kind),
    target: projectTarget(t, item, context),
  };
}
