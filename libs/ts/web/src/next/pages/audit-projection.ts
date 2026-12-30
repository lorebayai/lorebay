import type { Translate } from "@lorebay/ui/messages";
import type { AuditItem } from "../../api/audit";
import type { Person } from "../../api/people";
import {
  allowedRouteHref,
  type RouteNavigation,
} from "../../shell/route-navigation";
import { auditAction } from "../../views/people/audit-log/audit-words";
import type {
  AuditActorRecord,
  AuditEvent,
  AuditPerson,
  AuditSpace,
  AuditTarget,
} from "../../views/people/audit-log/model";
import { memberHref } from "../../views/people/members/model";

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
    case "operator":
      return { kind: "operator", name: actor.name, reason: actor.reason };
  }
}

function projectSpace(space: AuditItem["space"]): AuditSpace | undefined {
  if (!space) return undefined;
  return {
    id: space.id,
    ...(space.slug ? { slug: space.slug } : {}),
    ...(space.name ? { name: space.name } : {}),
  };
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
  if (item.kind === "audit_log.exported") return undefined;
  const { target, space } = item;
  if (!target) return undefined;

  const nav: RouteNavigation = {
    ...navigation,
    namespace: navigation.namespace ?? organization,
  };
  if (target.kind === "person") {
    const member = people.get(target.id);
    const address =
      member && !member.removed_at
        ? memberHref(organization, member, { ...nav, webBase })
        : undefined;
    const href = address ? allowedRouteHref(webBase, nav, address) : undefined;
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

  const href = target.short_link
    ? allowedRouteHref(webBase, nav, target.short_link)
    : undefined;
  if (target.kind === "agent") {
    return {
      kind: "agent",
      agent: {
        id: target.id,
        name: target.name ?? t("web.audit.projection.removedAgent"),
        ...(target.vendor?.name ? { harness: target.vendor.name } : {}),
      },
      ...(href ? { href } : {}),
    };
  }

  const key = target.key || undefined;
  const name = target.name || undefined;
  const label =
    name ??
    (target.kind === "account" ? target.id : undefined) ??
    space?.name ??
    undefined;
  if (!label && !key && !href) return undefined;

  return {
    kind: "object",
    id: target.id,
    ...(key ? { key } : {}),
    ...(name ? { name } : {}),
    ...(label ? { label } : {}),
    ...(target.vendor?.name ? { harness: target.vendor.name } : {}),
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
  const space = projectSpace(item.space);
  return {
    event_id: item.event_id,
    occurred_at: item.occurred_at,
    kind: item.kind,
    actor: projectActor(t, item.actor),
    action: auditAction(t, item.kind),
    target: projectTarget(t, item, context),
    ...(space ? { space } : {}),
  };
}
