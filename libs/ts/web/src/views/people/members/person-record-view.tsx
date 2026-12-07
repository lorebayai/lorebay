"use client";

import { AgentFace } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import { FactList } from "@lorebay/ui/fact-list";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import {
  RoleImpactDialog,
  RolePicker,
  roleLabel,
  type RoleChangeImpact,
} from "@lorebay/ui/role-picker";
import { ArrowLeft } from "lucide-react";
import { useContext, useId, useLayoutEffect, useRef, useState } from "react";
import type { HostRole, HostRoleAdapter, RoleChange } from "../../../host";
import { isReleased } from "../../../capabilities";
import { FrameWebBase } from "../../../shell/app-frame";
import { AddressStateView } from "../../../shell/not-found/address-state-view";
import { OfflineNotice } from "../../../shell/state-view";
import { MemberEffects } from "./member-effects";
import { PersonFace } from "./member-roster";
import {
  counted,
  followPeopleLink,
  memberDate,
  memberRole,
  peopleHref,
  peopleText,
  roleEffectLines,
  type CoreOrgRole,
  type MemberRecord,
  type MemberTarget,
  type MembersAvailability,
  type MemberWrite,
  type PeopleNamespace,
  type PeopleNavigation,
  type RemovalImpact,
} from "./model";
import styles from "./members.module.css";

type CoreRoleWrite =
  | { outcome: "done"; person: Pick<MemberRecord, "id" | "role"> }
  | { refusal: string };

export interface PersonRecordViewProps extends PeopleNavigation {
  namespace: PeopleNamespace;
  viewerId: string;
  roles: readonly HostRole[];
  member: MemberRecord;
  phone?: boolean;
  availability?: MembersAvailability;
  canManage?: boolean;
  canReadRegistry?: boolean;
  roleChange?: {
    core?: (target: MemberTarget, role: CoreOrgRole) => Promise<CoreRoleWrite>;
  } & (
    | { host?: never; impactFor?: never }
    | {
        host: HostRoleAdapter["changeRole"];
        /** Projects the completed host preview and its authorized effect data into the dialog. */
        impactFor: (
          preview: RoleChange,
          target: MemberTarget & { roleId: string },
        ) => RoleChangeImpact;
      }
  );
  removal?: {
    preview: (
      target: MemberTarget,
    ) => Promise<RemovalImpact | { refusal: string }>;
    confirm: (target: MemberTarget) => Promise<MemberWrite>;
  };
  onRetry?: () => void;
}

type IntentScope = { target: MemberTarget; origin: HTMLElement | null };
type RoleIntent = IntentScope & {
  kind: "role";
  from: string;
  to: string;
};
type RemoveIntent = IntentScope & { kind: "removal" };
type Intent = RoleIntent | RemoveIntent;
type RoleReview = {
  kind: "role";
  intent: RoleIntent;
  impact: RoleChangeImpact;
  confirm: () => Promise<WriteResult>;
};
type RemoveReview = {
  kind: "removal";
  intent: RemoveIntent;
  impact: RemovalImpact;
  confirm: () => Promise<WriteResult>;
  refusal?: string;
};
type WriteResult = { role?: string } | { refusal: string };
type RoleReceipt = { from: string; role: string; readyRole?: string };
type ReadyReview = RoleReview | RemoveReview;
type Operation =
  | ReadyReview
  | { kind: "loading" | "saving"; intent: Intent }
  | { kind: "done"; intent: Intent }
  | { kind: "failed"; intent: Intent; message: string; accepted?: true };

function coreRole(id: string): id is CoreOrgRole {
  return id === "admin" || id === "member";
}

export function PersonRecordView(props: PersonRecordViewProps) {
  const { namespace, member } = props;
  const identity = [namespace.id, member.id, member.added_at, member.removed_at]
    .map((part) => (part === null ? "-" : `${String(part.length)}:${part}`))
    .join("");
  return <Record key={identity} {...props} />;
}

function Record({
  namespace,
  member,
  roles,
  viewerId,
  phone = false,
  availability = "ready",
  canManage,
  canReadRegistry,
  roleChange,
  removal,
  onRetry,
  ...suppliedNavigation
}: PersonRecordViewProps) {
  const frameBase = useContext(FrameWebBase);
  const navigation = {
    ...suppliedNavigation,
    webBase: suppliedNavigation.webBase ?? frameBase,
  };
  const titleId = useId();
  const panel = useRef<HTMLElement>(null);
  const latest = useRef<Intent>(undefined);
  const accepted = useRef(new WeakSet<Intent>());
  const pendingWrites = useRef(new Set<string>());
  const [pickerOpen, setPickerOpen] = useState(false);
  const [operation, setOperation] = useState<Operation>();
  const [roleReceipt, setRoleReceipt] = useState<RoleReceipt>();
  const suppliedRole = memberRole(member, roles);
  const pendingRole =
    operation?.intent.kind === "role" ? operation.intent : undefined;
  const unacceptedRole =
    pendingRole &&
    operation &&
    (operation.kind === "role" ||
      operation.kind === "loading" ||
      (operation.kind === "failed" && !operation.accepted))
      ? pendingRole
      : undefined;
  const active =
    unacceptedRole &&
    (unacceptedRole.from !== suppliedRole ||
      !roles.some(({ id }) => id === unacceptedRole.to))
      ? undefined
      : operation;
  if (operation && !active) setOperation(undefined);
  useLayoutEffect(() => {
    const intent = latest.current;
    if (
      intent?.kind === "role" &&
      !accepted.current.has(intent) &&
      (intent.from !== suppliedRole ||
        !roles.some(({ id }) => id === intent.to))
    )
      latest.current = undefined;
  }, [roles, suppliedRole]);
  useLayoutEffect(
    () => () => {
      latest.current = undefined;
    },
    [],
  );
  // A stale frame can carry the pre-write role even after a ready read catches up.
  const readyRole =
    roleReceipt &&
    availability === "ready" &&
    (roleReceipt.readyRole !== undefined || suppliedRole !== roleReceipt.from)
      ? suppliedRole
      : roleReceipt?.readyRole;
  if (roleReceipt && readyRole !== roleReceipt.readyRole)
    setRoleReceipt({ ...roleReceipt, readyRole });
  const currentRole = readyRole ?? roleReceipt?.role ?? suppliedRole;
  const self = member.id === viewerId;
  const removed = Boolean(
    member.removed_at ||
    (active?.kind === "done" && active.intent.kind === "removal"),
  );
  const canEdit = Boolean(canManage && !removed);
  const canStart = canEdit && !phone && availability === "ready";
  const viaHost = Boolean(member.hostRoleId || !coreRole(currentRole));
  const person = {
    id: member.id,
    name: peopleText(member.name),
    organization: peopleText(namespace.name),
    current: currentRole,
    self,
  };
  const roleOptions = roles
    .map(({ id, label, description }) => ({
      id,
      label: peopleText(label),
      description: peopleText(description),
    }))
    .filter(
      ({ id }) =>
        id === currentRole ||
        (!viaHost && coreRole(id) ? roleChange?.core : roleChange?.host),
    );
  const canPick = canStart && roleOptions.some(({ id }) => id !== currentRole);
  if (!canPick && pickerOpen) setPickerOpen(false);
  const back = peopleHref("members", { namespace: namespace.slug }, navigation);
  const registry =
    canReadRegistry &&
    !phone &&
    peopleHref("agent_registry", { namespace: namespace.slug }, navigation);

  function intentScope(): IntentScope {
    return {
      target: { namespaceId: namespace.id, personId: member.id },
      origin:
        document.activeElement instanceof HTMLElement
          ? document.activeElement
          : null,
    };
  }
  function restoreFocus(intent: Intent) {
    if (latest.current !== intent) return null;
    return intent.origin?.isConnected ? intent.origin : panel.current;
  }
  function replace(intent: Intent, next: Operation | undefined) {
    setOperation((current) => (current?.intent === intent ? next : current));
  }

  async function apply(
    intent: Intent,
    run: () => Promise<WriteResult>,
    review?: RemoveReview,
  ) {
    const key = intent.kind === "role" ? `role:${intent.to}` : "removal";
    if (accepted.current.has(intent) || pendingWrites.current.has(key)) return;
    accepted.current.add(intent);
    pendingWrites.current.add(key);
    replace(intent, { kind: "saving", intent });
    try {
      const result = await run();
      if ("refusal" in result) {
        const refusal = result.refusal || "The change couldn’t be made.";
        replace(
          intent,
          review
            ? { ...review, refusal }
            : { kind: "failed", intent, message: refusal, accepted: true },
        );
        return;
      }
      if (intent.kind === "role" && result.role && latest.current === intent)
        setRoleReceipt({ from: intent.from, role: result.role });
      replace(intent, { kind: "done", intent });
    } catch {
      const message =
        intent.kind === "role"
          ? "Couldn’t change the role. Try again."
          : "Couldn’t remove the member. Try again.";
      replace(
        intent,
        review
          ? { ...review, refusal: message }
          : { kind: "failed", intent, message, accepted: true },
      );
    } finally {
      pendingWrites.current.delete(key);
    }
  }

  async function pickRole(to: string) {
    if (
      !canPick ||
      !roleChange ||
      pendingWrites.current.has(`role:${to}`) ||
      to === currentRole ||
      !roleOptions.some(({ id }) => id === to)
    )
      return;
    const intent: RoleIntent = {
      ...intentScope(),
      kind: "role",
      from: suppliedRole,
      to,
    };
    latest.current = intent;
    const { namespaceId, personId } = intent.target;
    const { core, host, impactFor } = roleChange;
    if (!viaHost && coreRole(to)) {
      if (!core) return;
      setOperation({ kind: "saving", intent });
      await apply(intent, async () => {
        const result = await core(intent.target, to);
        if ("refusal" in result) return result;
        return result.person.id === personId
          ? { role: result.person.role }
          : {
              refusal:
                "The member’s role couldn’t be verified. Refresh and try again.",
            };
      });
      return;
    }
    if (!host) return;
    setOperation({ kind: "loading", intent });
    try {
      const result = await host(namespaceId, personId, to, false);
      if (latest.current !== intent) return;
      if (result.applied) {
        replace(intent, {
          kind: "failed",
          intent,
          message: "Couldn’t review the role change. Try again.",
        });
        return;
      }
      const impact = impactFor(result, { ...intent.target, roleId: to });
      replace(intent, {
        kind: "role",
        intent,
        impact: {
          agents: impact.agents.map((agent) => ({
            ...agent,
            name: peopleText(agent.name),
          })),
          moreAgents: impact.moreAgents,
          passes: peopleText(
            [impact.passes, ...roleEffectLines(result)]
              .filter(Boolean)
              .join(" · "),
          ),
        },
        confirm: async () => {
          const receipt = await host(namespaceId, personId, to, true);
          return receipt.applied
            ? { role: to }
            : {
                refusal:
                  receipt.hostLines.join("\n") ||
                  "The role couldn’t be changed.",
              };
        },
      });
    } catch (error) {
      replace(intent, {
        kind: "failed",
        intent,
        message:
          error instanceof Error
            ? error.message
            : "Couldn’t review the role change. Try again.",
      });
    }
  }

  async function previewRemoval() {
    if (
      !canStart ||
      !removal ||
      removalPending ||
      pendingWrites.current.has("removal")
    )
      return;
    const intent: RemoveIntent = { ...intentScope(), kind: "removal" };
    latest.current = intent;
    const { preview, confirm } = removal;
    setOperation({ kind: "loading", intent });
    try {
      const impact = await preview(intent.target);
      if (latest.current !== intent) return;
      if ("refusal" in impact) {
        replace(intent, { kind: "failed", intent, message: impact.refusal });
        return;
      }
      replace(intent, {
        kind: "removal",
        intent,
        impact,
        confirm: async () => {
          const receipt = await confirm(intent.target);
          return "refusal" in receipt ? receipt : {};
        },
      });
    } catch (error) {
      replace(intent, {
        kind: "failed",
        intent,
        message:
          error instanceof Error
            ? error.message
            : "Couldn’t review the removal. Try again.",
      });
    }
  }

  if (availability === "loading") return <AddressStateView state="loading" />;
  if (availability === "failed")
    return (
      <AddressStateView
        state="error"
        phone={phone}
        onRetry={
          onRetry ??
          (() => {
            window.location.reload();
          })
        }
      />
    );

  const review =
    canStart &&
    ((active?.kind === "role" && roleChange?.host) ||
      (active?.kind === "removal" && removal))
      ? active
      : undefined;
  const removalPending =
    active?.intent.kind === "removal" && active.kind === "loading";
  const selectedRole =
    review?.kind === "role"
      ? roleOptions.find(({ id }) => id === review.intent.to)
      : undefined;
  const roleValue = removed
    ? "Former member"
    : peopleText(roleLabel(roles, currentRole));
  const facts = [
    {
      label: "Role",
      value: canPick ? (
        <RolePicker
          person={person}
          roles={roleOptions}
          lockedReason={
            active?.kind === "saving" ? "The change is being saved." : undefined
          }
          open={pickerOpen}
          onOpenChange={setPickerOpen}
          onRoleChange={(id) => {
            setPickerOpen(false);
            void pickRole(id);
          }}
        />
      ) : (
        roleValue
      ),
    },
    { label: "Joined", value: memberDate(member.added_at) },
    ...(member.removed_at
      ? [
          {
            label: member.left ? "Left" : "Removed",
            value: memberDate(member.removed_at),
          },
        ]
      : []),
  ];

  return (
    <section
      className={styles.pane}
      data-phone={phone || undefined}
      aria-labelledby={titleId}
      ref={panel}
      tabIndex={-1}
    >
      <header className={styles.paneTitle}>
        {back && (
          <Link
            href={back}
            className={styles.back}
            onClick={(event) => {
              followPeopleLink(event, back, navigation.onNavigate);
            }}
          >
            <Icon icon={ArrowLeft} /> Back to Members
          </Link>
        )}
        <h2 className={styles.identity} id={titleId}>
          <PersonFace name={member.name} photo={member.photo} />
          <span>
            <bdi>{person.name}</bdi>
            {self && <small> · You</small>}
          </span>
        </h2>
      </header>
      <div className={styles.paneBody}>
        {availability === "stale" && <OfflineNotice onRetry={onRetry} />}
        <FactList
          facts={facts}
          variant="detail"
          valueStyle="plain"
          phone={phone}
          className={styles.facts}
        />
        {active?.kind === "loading" && canStart && (
          <p role="status" className={styles.muted}>
            Reviewing the change…
          </p>
        )}
        {active?.kind === "saving" && canStart && (
          <p role="status" className={styles.muted}>
            Saving the change…
          </p>
        )}
        {active?.kind === "failed" && canStart && (
          <Notice tone="danger" role="alert">
            {peopleText(active.message)}
          </Notice>
        )}
        {active?.kind === "done" &&
          availability === "ready" &&
          !phone &&
          canManage && (
            <Notice tone="success" role="status">
              {active.intent.kind === "role"
                ? "Role changed."
                : "Member removed."}
            </Notice>
          )}
        <section className={styles.memberAgents} aria-label="Sponsored agents">
          <h3>{counted(member.agents, "agent")}</h3>
          {member.sponsoredAgents.length > 0 && (
            <ul>
              {member.sponsoredAgents.map((agent) => (
                <li className={styles.identity} key={agent.id}>
                  <AgentFace agent={agent} size="compact" />
                  <span>
                    <bdi>{peopleText(agent.name)}</bdi>
                    {agent.harness && (
                      <HarnessLogo
                        harness={agent.harness}
                        presentation="nested"
                      />
                    )}
                    {agent.vendor && ` · ${peopleText(agent.vendor)}`}
                  </span>
                </li>
              ))}
            </ul>
          )}
          {registry && member.agents > 0 && (
            <Link
              className={styles.registryLink}
              href={registry}
              onClick={(event) => {
                followPeopleLink(event, registry, navigation.onNavigate);
              }}
            >
              See agents in the registry
            </Link>
          )}
        </section>
        {phone && canEdit && (roleChange || removal) && (
          <p className={styles.muted}>
            Change roles and remove members on a computer.
          </p>
        )}
        {canStart && removal && (
          <Button
            className={styles.remove}
            type="button"
            variant="danger"
            disabled={removalPending || active?.kind === "saving"}
            onClick={() => void previewRemoval()}
          >
            Remove
          </Button>
        )}
      </div>
      {review?.kind === "role" && selectedRole && (
        <RoleImpactDialog
          open
          person={person}
          impact={review.impact}
          currentLabel={roleValue}
          option={selectedRole}
          finalFocus={() => restoreFocus(review.intent)}
          onOpenChange={(open, details) => {
            if (!open && details.reason !== "action")
              replace(review.intent, undefined);
          }}
          onConfirm={() => {
            void apply(review.intent, review.confirm);
          }}
        />
      )}
      {review?.kind === "removal" && (
        <MemberEffects
          name={person.name}
          organization={person.organization}
          impact={
            isReleased("webhooks", navigation.released)
              ? review.impact
              : { ...review.impact, webhooks: undefined }
          }
          failure={review.refusal && peopleText(review.refusal)}
          finalFocus={() => restoreFocus(review.intent)}
          onClose={() => {
            replace(review.intent, undefined);
          }}
          onConfirm={() => {
            void apply(review.intent, review.confirm, review);
          }}
        />
      )}
    </section>
  );
}
