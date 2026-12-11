"use client";

import { AgentFace } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import { Delayed } from "@lorebay/ui/delayed";
import { FactList } from "@lorebay/ui/fact-list";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  RoleImpactDialog,
  RolePicker,
  roleLabel,
  type MemberRoleOption,
  type RoleChangeImpact,
} from "@lorebay/ui/role-picker";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ArrowLeft, Check } from "lucide-react";
import {
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  useSyncExternalStore,
  type ReactNode,
} from "react";
import type { HostRole, HostRoleAdapter, RoleChange } from "../../../host";
import { isReleased } from "../../../capabilities";
import { FrameWebBase } from "../../../shell/app-frame";
import { OfflineNotice } from "../../../shell/state-view";
import { MemberEffects } from "./member-effects";
import { PersonFace } from "./member-roster";
import {
  counted,
  followPeopleLink,
  formatCount,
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
  /** Loading and failed hide the record; use them until the first read succeeds. */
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
    preview: (target: MemberTarget) => Promise<RemovalImpact>;
    confirm: (target: MemberTarget) => Promise<MemberWrite>;
  };
  onRetry?: () => void;
  initialOperation?: MemberOperation;
}

type RoleIntent = { kind: "role"; from: string; to: string };
type RemovalIntent = { kind: "removal" };
type Intent = RoleIntent | RemovalIntent;
type WriteResult = { role?: string } | { refusal: string };
type RoleReview = {
  kind: "role";
  intent: RoleIntent;
  impact: RoleChangeImpact;
  confirm: () => Promise<WriteResult>;
  sent?: boolean;
};
type RemovalReview = {
  kind: "removal";
  intent: RemovalIntent;
  impact: RemovalImpact;
  confirm: () => Promise<WriteResult>;
  outcome?: WriteOutcome;
};

/** One change to the person, from the choice to the server's answer. */
export type MemberOperation =
  | RoleReview
  | RemovalReview
  | { kind: "loading"; intent: Intent }
  | { kind: "saving"; intent: RoleIntent }
  | { kind: "done"; intent: Intent }
  | { kind: "outcome"; intent: Intent; outcome: WriteOutcome; sent?: boolean };

type RoleReceipt = {
  intent: RoleIntent;
  readyRoleAtAnswer: string | undefined;
  role: string;
  readyRole?: string;
};
type ClosingReview =
  (RoleReview & { option: MemberRoleOption }) | RemovalReview;
type PendingWrite = { kind: "pending"; intent: Intent };
type UnresolvedWrite =
  | PendingWrite
  | { kind: "outcome"; intent: Intent; outcome: WriteOutcome; sent: true };

const agentsShown = 3;
const noAnswer = "No answer came back. Reload to see if it saved.";

// A keyed record can unmount while its write still needs to block another send.
const unresolvedWrites = new Map<string, UnresolvedWrite>();
const writeListeners = new Set<() => void>();

function subscribeToWrites(listener: () => void) {
  writeListeners.add(listener);
  return () => {
    writeListeners.delete(listener);
  };
}

function publishWrite(identity: string, write?: UnresolvedWrite) {
  if (write) unresolvedWrites.set(identity, write);
  else unresolvedWrites.delete(identity);
  for (const listener of writeListeners) listener();
}

function beginWrite(identity: string, intent: Intent) {
  if (unresolvedWrites.has(identity)) return;
  const pending: PendingWrite = { kind: "pending", intent };
  publishWrite(identity, pending);
  return pending;
}

function settleWrite(
  identity: string,
  pending: PendingWrite,
  outcome?: WriteOutcome,
) {
  if (unresolvedWrites.get(identity) !== pending) return;
  publishWrite(
    identity,
    outcome?.kind === "unknown"
      ? { kind: "outcome", intent: pending.intent, outcome, sent: true }
      : undefined,
  );
}

async function answer(run: () => Promise<WriteResult>) {
  try {
    const result = await run();
    return "refusal" in result
      ? {
          outcome: {
            kind: "refused",
            message: peopleText(result.refusal),
          } satisfies WriteOutcome,
        }
      : { role: result.role };
  } catch {
    return {
      outcome: { kind: "unknown", message: noAnswer } satisfies WriteOutcome,
    };
  }
}

function coreRole(id: string): id is CoreOrgRole {
  return id === "admin" || id === "member";
}

function displayRoleOption({ id, label, description }: MemberRoleOption) {
  return { id, label: peopleText(label), description: peopleText(description) };
}

export function PersonRecordView(props: PersonRecordViewProps) {
  const { viewerId, namespace, member } = props;
  const identity = [viewerId, namespace.id, member.id, member.added_at]
    .map((part) => `${String(part.length)}:${part}`)
    .join("");
  return <Record key={identity} identity={identity} {...props} />;
}

function RecordLoading() {
  return (
    <div role="status">
      <Delayed>
        <VisuallyHidden>Loading the person’s record…</VisuallyHidden>
        <div className={styles.recordLoading} aria-busy="true">
          <div className={styles.identity}>
            <Skeleton shape="circle" className={styles.loadingFace} />
            <div className={styles.loadingName}>
              <Skeleton />
            </div>
          </div>
          {["role", "joined"].map((fact) => (
            <div className={styles.loadingFact} key={fact}>
              <Skeleton />
              <Skeleton />
            </div>
          ))}
        </div>
      </Delayed>
    </div>
  );
}

function SponsoredAgents({
  member,
  phone,
  children,
}: {
  member: MemberRecord;
  phone: boolean;
  children?: ReactNode;
}) {
  const [all, setAll] = useState(false);
  const disclosure = useRef<HTMLButtonElement>(null);
  const agents = member.sponsoredAgents;
  const shown = all ? agents : agents.slice(0, agentsShown);
  const unlisted = member.agents - agents.length;
  const Count = phone ? "h2" : "h3";
  useLayoutEffect(() => {
    const button = disclosure.current;
    if (button?.matches(":focus-visible")) {
      button.scrollIntoView({
        block: "nearest",
        inline: "nearest",
        behavior: "instant",
      });
    }
  }, [all]);
  return (
    <section className={styles.memberAgents} aria-label="Sponsored agents">
      <Count>{counted(member.agents, "agent")}</Count>
      {shown.length > 0 && (
        <ul>
          {shown.map((agent) => (
            <li className={styles.identity} key={agent.id}>
              <AgentFace agent={agent} size="compact" />
              <span>
                <bdi>{peopleText(agent.name)}</bdi>
                {agent.harness && (
                  <>
                    {" "}
                    <HarnessLogo
                      harness={agent.harness}
                      presentation="nested"
                    />
                  </>
                )}
                {agent.vendor && ` ${peopleText(agent.vendor)}`}
              </span>
            </li>
          ))}
        </ul>
      )}
      {unlisted > 0 && shown.length > 0 && shown.length === agents.length && (
        <p className={styles.unlisted}>
          and {formatCount.format(unlisted)} more
        </p>
      )}
      {agents.length > agentsShown && (
        <Button
          ref={disclosure}
          className={styles.allAgents}
          variant="ghost"
          size="sm"
          type="button"
          aria-expanded={all}
          onClick={() => {
            setAll(!all);
          }}
        >
          {all
            ? "Show less"
            : `Show ${formatCount.format(agents.length - agentsShown)} more`}
        </Button>
      )}
      {children}
    </section>
  );
}

function Record({
  identity,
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
  initialOperation,
  ...suppliedNavigation
}: PersonRecordViewProps & { identity: string }) {
  const frameBase = useContext(FrameWebBase);
  const navigation = {
    ...suppliedNavigation,
    webBase: suppliedNavigation.webBase ?? frameBase,
  };
  const titleId = useId();
  const section = useRef<HTMLElement>(null);
  const backLink = useRef<HTMLAnchorElement>(null);
  const title = useRef<HTMLHeadingElement>(null);
  const picker = useRef<HTMLButtonElement>(null);
  const remove = useRef<HTMLButtonElement>(null);
  const unresolved = useSyncExternalStore(
    subscribeToWrites,
    () => unresolvedWrites.get(identity),
    () => undefined,
  );
  const [pickerOpen, setPickerOpen] = useState(false);
  const [operation, setOperation] = useState(initialOperation);
  const [roleReceipt, setRoleReceipt] = useState<RoleReceipt>();
  const [previewOption, setPreviewOption] = useState<{
    intent: RoleIntent;
    option: MemberRoleOption;
  }>();
  // The dialog stays mounted through closing so it can return focus.
  const [closingReview, setClosingReview] = useState<ClosingReview>();
  const suppliedRole = memberRole(member, roles);
  const lastReadyRole = useRef<string>(undefined);
  useLayoutEffect(() => {
    if (availability === "ready") lastReadyRole.current = suppliedRole;
  }, [availability, suppliedRole]);
  const unsentRole =
    operation?.intent.kind === "role" &&
    (operation.kind === "loading" ||
      (operation.kind === "role" && !operation.sent) ||
      (operation.kind === "outcome" &&
        !operation.sent &&
        operation.outcome.kind !== "unknown"))
      ? operation.intent
      : undefined;
  const unsentOption = unsentRole
    ? roles.find(({ id }) => id === unsentRole.to)
    : undefined;
  const snapshot =
    previewOption && previewOption.intent === operation?.intent
      ? previewOption.option
      : undefined;
  const invalidPreview =
    unsentRole &&
    (unsentRole.from !== suppliedRole ||
      !unsentOption ||
      (snapshot &&
        (snapshot.label !== unsentOption.label ||
          snapshot.description !== unsentOption.description)));
  // A stale frame can carry the pre-write role even after a ready read catches up.
  const readyRole =
    roleReceipt &&
    availability === "ready" &&
    (roleReceipt.readyRole !== undefined ||
      suppliedRole !== roleReceipt.readyRoleAtAnswer)
      ? suppliedRole
      : roleReceipt?.readyRole;
  if (roleReceipt && readyRole !== roleReceipt.readyRole)
    setRoleReceipt({ ...roleReceipt, readyRole });
  const superseded =
    roleReceipt &&
    operation?.kind === "done" &&
    operation.intent === roleReceipt.intent &&
    readyRole !== undefined &&
    readyRole !== roleReceipt.role;
  const local = invalidPreview || superseded ? undefined : operation;
  if (operation && !local) {
    if (operation.kind === "role" && snapshot)
      setClosingReview({ ...operation, option: displayRoleOption(snapshot) });
    setOperation(undefined);
  }
  const pending = unresolved?.kind === "pending";
  const active =
    unresolved?.kind === "outcome"
      ? local?.kind === "removal" && local.intent === unresolved.intent
        ? { ...local, outcome: unresolved.outcome }
        : unresolved
      : pending && local?.intent !== unresolved.intent
        ? undefined
        : local;
  const currentRole = readyRole ?? roleReceipt?.role ?? suppliedRole;
  const self = member.id === viewerId;
  const done = active?.kind === "done" ? active.intent.kind : undefined;
  const removed = Boolean(member.removed_at || done === "removal");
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
    .map(displayRoleOption)
    .filter(
      ({ id }) =>
        id === currentRole ||
        (!viaHost && coreRole(id) ? roleChange?.core : roleChange?.host),
    );
  const outcome = active?.kind === "outcome" ? active : undefined;
  const locked =
    outcome?.outcome.kind === "unknown" ||
    (active?.kind === "removal" && active.outcome?.kind === "unknown");
  const roleChecking =
    active?.kind === "loading" && active.intent.kind === "role";
  const roleRunning =
    roleChecking ||
    active?.kind === "saving" ||
    (pending && active?.kind !== "role" && active?.kind !== "removal");
  const removalChecking =
    active?.kind === "loading" && active.intent.kind === "removal";
  const removalPending = pending && unresolved.intent.kind === "removal";
  const hasOtherRole = roleOptions.some(({ id }) => id !== currentRole);
  const canPick = canStart && (hasOtherRole || locked || roleRunning);
  const phoneRoleNote =
    phone && canEdit && hasOtherRole && availability === "ready" && !locked;
  if (!canPick && pickerOpen) setPickerOpen(false);
  const back = peopleHref("members", { namespace: namespace.slug }, navigation);
  const registry =
    canReadRegistry &&
    !phone &&
    peopleHref("agent_registry", { namespace: namespace.slug }, navigation);

  const target = { namespaceId: namespace.id, personId: member.id };

  function replace(
    current: MemberOperation,
    next: MemberOperation | undefined,
  ) {
    setOperation((held) => (held?.intent === current.intent ? next : held));
  }

  async function changeRole(
    current: { kind: "saving"; intent: RoleIntent } | RoleReview,
    run: () => Promise<WriteResult>,
    option?: MemberRoleOption,
  ) {
    if (locked) return;
    const { intent } = current;
    const pending = beginWrite(identity, intent);
    if (!pending) return;
    if (current.kind === "saving") {
      setOperation(current);
    } else {
      if (!snapshot) {
        const currentOption = roles.find(({ id }) => id === intent.to);
        if (currentOption)
          setPreviewOption({ intent, option: { ...currentOption } });
      }
      replace(current, { ...current, sent: true });
    }
    const result = await answer(run);
    if (current.kind === "role" && option)
      setClosingReview({ ...current, option });
    if (result.outcome) {
      replace(current, {
        kind: "outcome",
        intent,
        outcome: result.outcome,
        sent: true,
      });
    } else {
      setRoleReceipt({
        intent,
        readyRoleAtAnswer: lastReadyRole.current,
        role: result.role ?? intent.to,
      });
      replace(current, { kind: "done", intent });
    }
    settleWrite(identity, pending, result.outcome);
  }

  async function pickRole(to: string) {
    const option = roles.find(({ id }) => id === to);
    if (
      !canPick ||
      !roleChange ||
      locked ||
      unresolvedWrites.has(identity) ||
      to === currentRole ||
      !option ||
      !roleOptions.some(({ id }) => id === to)
    )
      return;
    const intent: RoleIntent = { kind: "role", from: suppliedRole, to };
    const { core, host, impactFor } = roleChange;
    if (!viaHost && coreRole(to)) {
      if (!core) return;
      const saving = { kind: "saving", intent } as const;
      await changeRole(saving, async () => {
        const result = await core(target, to);
        if ("refusal" in result)
          return { refusal: result.refusal || "The role couldn’t be changed." };
        return result.person.id === target.personId
          ? { role: result.person.role }
          : {
              refusal:
                "The member’s role couldn’t be verified. Refresh and try again.",
            };
      });
      return;
    }
    if (!host) return;
    const loading = { kind: "loading", intent } as const;
    const failed: MemberOperation = {
      kind: "outcome",
      intent,
      outcome: {
        kind: "failed",
        message: "Couldn’t check what this role changes.",
      },
    };
    setPreviewOption({ intent, option: { ...option } });
    setOperation(loading);
    try {
      const result = await host(target.namespaceId, target.personId, to, false);
      if (result.applied) {
        replace(loading, failed);
        return;
      }
      const impact = impactFor(result, { ...target, roleId: to });
      replace(loading, {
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
              .join("\n"),
          ),
        },
        confirm: async () => {
          const receipt = await host(
            target.namespaceId,
            target.personId,
            to,
            true,
          );
          return receipt.applied
            ? { role: to }
            : {
                refusal:
                  receipt.hostLines.join("\n") ||
                  "The role couldn’t be changed.",
              };
        },
      });
    } catch {
      replace(loading, failed);
    }
  }

  async function previewRemoval() {
    if (
      !canStart ||
      !removal ||
      locked ||
      roleRunning ||
      removalChecking ||
      unresolvedWrites.has(identity)
    )
      return;
    const intent: RemovalIntent = { kind: "removal" };
    const loading = { kind: "loading", intent } as const;
    const { preview, confirm } = removal;
    setOperation(loading);
    try {
      const impact = await preview(target);
      replace(loading, {
        kind: "removal",
        intent,
        impact,
        outcome: impact.refusal
          ? { kind: "refused", message: peopleText(impact.refusal) }
          : undefined,
        confirm: async () => {
          const receipt = await confirm(target);
          return "refusal" in receipt ? receipt : {};
        },
      });
    } catch {
      replace(loading, {
        kind: "outcome",
        intent,
        outcome: {
          kind: "failed",
          message: "Couldn’t check what this removal changes.",
        },
      });
    }
  }

  async function confirmRemoval(review: RemovalReview) {
    if (locked || review.outcome?.kind === "pending") return false;
    const { intent } = review;
    const pending = beginWrite(identity, intent);
    if (!pending) return false;
    replace(review, { ...review, outcome: { kind: "pending" } });
    const { outcome } = await answer(review.confirm);
    if (outcome) {
      replace(review, { ...review, outcome });
    } else {
      setClosingReview({ ...review, outcome: undefined });
      replace(review, { kind: "done", intent });
    }
    settleWrite(identity, pending, outcome);
    return !outcome;
  }

  const openRoleReview =
    active?.kind === "role" && (active.sent || (canStart && roleChange?.host))
      ? active
      : undefined;
  const roleReview =
    openRoleReview ??
    (closingReview?.kind === "role" ? closingReview : undefined);
  const selectedRole = openRoleReview
    ? openRoleReview.sent && snapshot
      ? displayRoleOption(snapshot)
      : roleOptions.find(({ id }) => id === openRoleReview.intent.to)
    : closingReview?.kind === "role"
      ? closingReview.option
      : undefined;
  const openRemovalReview =
    active?.kind === "removal" &&
    (active.outcome?.kind === "pending" ||
      active.outcome?.kind === "unknown" ||
      (canStart && removal))
      ? active
      : undefined;
  const removalReview =
    openRemovalReview ??
    (closingReview?.kind === "removal" ? closingReview : undefined);
  const roleOutcome = outcome?.intent.kind === "role" ? outcome : undefined;
  const retryRole =
    roleOutcome?.intent.kind === "role" ? roleOutcome.intent.to : undefined;
  const removalOutcome =
    outcome?.intent.kind === "removal" ? outcome.outcome : undefined;
  const roleValue = removed
    ? "Former member"
    : peopleText(roleLabel(roles, currentRole));
  const facts = [
    {
      label: "Role",
      value:
        canPick || roleOutcome || done === "role" || phoneRoleNote ? (
          <span className={styles.roleFact}>
            <span className={styles.roleChoice}>
              {canPick ? (
                <RolePicker
                  ref={picker}
                  person={person}
                  roles={roleOptions}
                  loading={roleRunning}
                  lockedReason={locked ? noAnswer : undefined}
                  open={pickerOpen}
                  onOpenChange={setPickerOpen}
                  onRoleChange={(id) => {
                    setPickerOpen(false);
                    void pickRole(id);
                  }}
                />
              ) : (
                roleValue
              )}
              {phoneRoleNote && (
                <span className={styles.muted}>Change on a computer</span>
              )}
              <span role="status">
                {done === "role" && (
                  <span className={styles.saved}>
                    <Icon icon={Check} /> Saved
                  </span>
                )}
              </span>
            </span>
            <OutcomeLine
              outcome={roleOutcome?.outcome}
              onRetry={
                canPick && retryRole !== undefined
                  ? () => {
                      picker.current?.focus();
                      void pickRole(retryRole);
                    }
                  : undefined
              }
            />
          </span>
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

  const showRecord = availability === "ready" || availability === "stale";
  const Title = phone ? "h1" : "h2";

  return (
    <section
      ref={section}
      tabIndex={-1}
      className={styles.pane}
      data-phone={phone || undefined}
      aria-labelledby={showRecord ? titleId : undefined}
      aria-label={showRecord ? undefined : "Member"}
    >
      <header className={styles.paneTitle}>
        {back && (
          <Link
            ref={backLink}
            href={back}
            className={styles.back}
            onClick={(event) => {
              followPeopleLink(event, back, navigation.onNavigate);
            }}
          >
            <Icon icon={ArrowLeft} /> Back to Members
          </Link>
        )}
        {showRecord && (
          <Title
            className={styles.identity}
            id={titleId}
            ref={title}
            tabIndex={-1}
            data-pane-heading
          >
            <PersonFace name={member.name} photo={member.photo} />
            <span>
              <bdi>{person.name}</bdi>
              {self && <small>{"\u00a0·\u00a0You"}</small>}
            </span>
          </Title>
        )}
      </header>
      <div className={styles.paneBody}>
        {availability === "loading" ? (
          <RecordLoading />
        ) : availability === "failed" ? (
          <OutcomeLine
            outcome={{
              kind: "failed",
              message: "Couldn’t load this person’s record.",
            }}
            onRetry={() => {
              (backLink.current ?? section.current)?.focus();
              if (onRetry) onRetry();
              else window.location.reload();
            }}
          />
        ) : (
          <>
            {availability === "stale" && <OfflineNotice onRetry={onRetry} />}
            <div role="status">
              {done === "removal" && (
                <Notice tone="success">{person.name} was removed.</Notice>
              )}
            </div>
            <FactList
              facts={facts}
              variant="detail"
              valueStyle="plain"
              phone={phone}
              className={styles.facts}
            />
            <SponsoredAgents member={member} phone={phone}>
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
            </SponsoredAgents>
            {((canStart && removal) || removalOutcome) && (
              <div className={styles.remove}>
                <OutcomeLine
                  outcome={removalOutcome}
                  onRetry={
                    canStart && removal
                      ? () => {
                          remove.current?.focus();
                          void previewRemoval();
                        }
                      : undefined
                  }
                />
                {canStart && removal && (
                  <Button
                    ref={remove}
                    type="button"
                    disabled={locked || roleRunning || removalPending}
                    focusableWhenDisabled
                    loading={
                      removalChecking ||
                      (removalPending && active?.kind !== "removal")
                    }
                    onClick={() => void previewRemoval()}
                  >
                    Remove
                  </Button>
                )}
              </div>
            )}
          </>
        )}
      </div>
      {showRecord && roleReview && selectedRole && (
        <RoleImpactDialog
          open={Boolean(openRoleReview)}
          person={person}
          impact={roleReview.impact}
          currentLabel={roleValue}
          option={selectedRole}
          finalFocus={() => picker.current ?? title.current}
          onOpenChange={(open, details) => {
            if (open || details.reason === "action") return;
            setClosingReview({ ...roleReview, option: selectedRole });
            replace(roleReview, undefined);
          }}
          onOpenChangeComplete={(open) => {
            if (!open) setClosingReview(undefined);
          }}
          onConfirm={() =>
            openRoleReview &&
            changeRole(openRoleReview, openRoleReview.confirm, selectedRole)
          }
        />
      )}
      {showRecord && removalReview && (
        <MemberEffects
          open={Boolean(openRemovalReview)}
          name={person.name}
          organization={person.organization}
          impact={
            isReleased("webhooks", navigation.released)
              ? removalReview.impact
              : { ...removalReview.impact, webhooks: undefined }
          }
          outcome={removalReview.outcome}
          finalFocus={() => remove.current ?? title.current}
          onClose={() => {
            const { intent, outcome } = removalReview;
            setClosingReview(removalReview);
            replace(
              removalReview,
              outcome?.kind === "unknown"
                ? { kind: "outcome", intent, outcome }
                : undefined,
            );
          }}
          onClosed={() => {
            setClosingReview(undefined);
          }}
          onConfirm={() => confirmRemoval(removalReview)}
        />
      )}
    </section>
  );
}
