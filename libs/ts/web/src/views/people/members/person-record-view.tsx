"use client";

import { useFormats } from "@lorebay/ui/format";
import { useTranslations } from "#translator";
import { AgentFace } from "@lorebay/ui/at-work-now";
import { Button } from "@lorebay/ui/button";
import { Delayed } from "@lorebay/ui/delayed";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@lorebay/ui/menu";
import type { MemberDisplayColumn } from "../../../slots";
import { FactList } from "@lorebay/ui/fact-list";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Icon } from "@lorebay/ui/icon";
import { usePhonePreference } from "@lorebay/ui/popover";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import type { Translate } from "@lorebay/ui/messages";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  RoleImpactDialog,
  RolePicker,
  RolePickerFullScreen,
  firstName,
  roleLabel,
  type MemberRoleOption,
  type RoleChangeImpact,
} from "@lorebay/ui/role-picker";
import { SettingsRow, SettingsRows } from "@lorebay/ui/settings-row";
import { SidePanelActions } from "@lorebay/ui/side-panel";
import { Skeleton } from "@lorebay/ui/skeleton";
import { Spinner } from "@lorebay/ui/spinner";
import { SettingsTray } from "@lorebay/ui/tray";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { ArrowLeft, Check, Ellipsis } from "lucide-react";
import {
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { releasedRoles, type HostRole, type RoleChange } from "../../../host";
import { isReleased } from "../../../capabilities";
import { FrameWebBase } from "../../../shell/app-frame";
import { FrameContext } from "../../../shell/frame-context";
import { OfflineNotice } from "../../../shell/state-view";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { MemberEffects } from "./member-effects";
import { PersonFace } from "./member-roster";
import {
  followPeopleLink,
  memberDate,
  memberRole,
  peopleHref,
  peopleText,
  roleChangeDirections,
  roleImpact,
  type CoreOrgRole,
  type MemberRecord,
  type MemberMessage,
  type MemberRefusal,
  type MemberTarget,
  type MembersAvailability,
  type MemberWrite,
  type PeopleNamespace,
  type PeopleNavigation,
  type RemovalImpact,
} from "./model";
import { RoleChangeEffects } from "./role-change-effects";
import styles from "./members.module.css";

type CoreRoleWrite =
  | { outcome: "done"; person: Pick<MemberRecord, "id" | "role"> }
  | MemberRefusal;

export interface PersonRecordViewProps extends PeopleNavigation {
  namespace: PeopleNamespace;
  viewerId: string;
  roles: readonly HostRole[];
  member: MemberRecord;
  factsFromHost?: readonly MemberDisplayColumn[];
  phone?: boolean;
  /** Loading and failed hide the record; use them until the first read succeeds. */
  availability?: MembersAvailability;
  canManage?: boolean;
  canReadRegistry?: boolean;
  roleChange?: {
    core?: (target: MemberTarget, role: CoreOrgRole) => Promise<CoreRoleWrite>;
    host?: (
      target: MemberTarget,
      roleId: string,
      confirm: boolean,
    ) => Promise<RoleChange | MemberRefusal>;
  };
  removal?: {
    preview: (target: MemberTarget) => Promise<RemovalImpact>;
    confirm: (
      target: MemberTarget,
    ) => Promise<MemberWrite | { impact: RemovalImpact }>;
  };
  onRetry?: () => void;
  initialOperation?: MemberOperation;
  resumed?: { id: string; operation: MemberOperation };
}

type RoleIntent = { kind: "role"; from: string; to: string };
type RemovalIntent = { kind: "removal" };
type Intent = RoleIntent | RemovalIntent;
type WriteResult =
  | { role?: string }
  | MemberRefusal
  | { preview: RoleChange }
  | { impact: RemovalImpact };
type RoleReview = {
  kind: "role";
  intent: RoleIntent;
  change: RoleChange;
  impact: RoleChangeImpact;
  confirm: () => Promise<WriteResult>;
  sent?: boolean;
  outcome?: MemberOutcome;
  previewChanged?: boolean;
};
type RemovalReview = {
  kind: "removal";
  intent: RemovalIntent;
  impact: RemovalImpact;
  confirm: () => Promise<WriteResult>;
  outcome?: MemberOutcome;
  previewChanged?: boolean;
};

/** One change to the person, from the choice to the server's answer. */
export type MemberOperation = (
  | RoleReview
  | RemovalReview
  | { kind: "loading"; intent: Intent; resumed?: true }
  | { kind: "saving"; intent: RoleIntent }
  | { kind: "done"; intent: Intent }
  | {
      kind: "outcome";
      intent: Intent;
      outcome: MemberOutcome;
      sent?: boolean;
      retry?: () => void;
      dismiss?: () => void;
    }
) & { option?: MemberRoleOption };

type RoleReceipt = {
  from: string;
  role: string;
  readyRole?: string;
  canUndo?: boolean;
};
const agentsShown = 3;

export type MemberOutcome = WriteOutcome & MemberMessage;

function memberOutcome(t: Translate, outcome: MemberOutcome | undefined) {
  if (!outcome) return undefined;
  const { organization, ...values } = outcome.values ?? {};
  return {
    kind: outcome.kind,
    message: outcome.messageKey
      ? t(outcome.messageKey, {
          ...values,
          ...(organization !== undefined && {
            organization: `\u2068${peopleText(t, organization)}\u2069`,
          }),
          brand: t("brand"),
        })
      : outcome.message && peopleText(t, outcome.message),
  };
}

async function answer(run: () => Promise<WriteResult>) {
  try {
    const result = await run();
    if ("preview" in result) return { preview: result.preview };
    if ("impact" in result) return { impact: result.impact };
    return "refusal" in result
      ? {
          outcome: {
            kind: "refused",
            message: result.refusal,
            messageKey: result.messageKey,
            values: result.values,
          } satisfies MemberOutcome,
        }
      : { role: result.role };
  } catch {
    return {
      outcome: {
        kind: "unknown",
        messageKey: "web.people.personRecordView.noAnswer",
      } satisfies MemberOutcome,
    };
  }
}

function coreRole(id: string): id is CoreOrgRole {
  return id === "admin" || id === "member";
}

function displayRoleOption(
  t: Translate,
  { id, label, description, badge }: MemberRoleOption,
) {
  return {
    id,
    label: peopleText(t, label),
    description: peopleText(t, description),
    badge: badge && peopleText(t, badge),
  };
}

export function PersonRecordView(props: PersonRecordViewProps) {
  const { viewerId, namespace, member } = props;
  const identity = [viewerId, namespace.id, member.id, member.added_at]
    .map((part) => `${String(part.length)}:${part}`)
    .join("");
  return <Record key={identity} {...props} />;
}

function RecordLoading() {
  const t = useTranslations();
  return (
    <div role="status">
      <Delayed>
        <VisuallyHidden>
          {t("web.people.personRecordView.loadingThePersonsRecord")}
        </VisuallyHidden>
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
  children,
}: {
  member: MemberRecord;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const [all, setAll] = useState(false);
  const disclosure = useRef<HTMLButtonElement>(null);
  const agents = member.sponsoredAgents;
  const shown = all ? agents : agents.slice(0, agentsShown);
  const unlisted = member.agents - agents.length;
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
    <section
      className={styles.memberAgents}
      aria-label={t("web.people.personRecordView.sponsoredAgents")}
    >
      {shown.length > 0 && (
        <ul>
          {shown.map((agent) => (
            <li className={styles.identity} key={agent.id}>
              <AgentFace agent={agent} size="compact" />
              <span>
                <bdi>{peopleText(t, agent.name)}</bdi>
                {(agent.harness || agent.vendor) && (
                  <>
                    {" · "}
                    {agent.harness && (
                      <HarnessLogo
                        harness={agent.harness}
                        namedBy={
                          agent.vendor
                            ? peopleText(t, agent.vendor)
                            : peopleText(t, agent.name)
                        }
                        presentation="nested"
                      />
                    )}
                    {agent.harness && agent.vendor && " "}
                    {agent.vendor && peopleText(t, agent.vendor)}
                  </>
                )}
              </span>
            </li>
          ))}
        </ul>
      )}
      {unlisted > 0 && shown.length > 0 && shown.length === agents.length && (
        <p className={styles.unlisted}>
          {t("web.people.personRecordView.unlisted", { count: unlisted })}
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
            ? t("web.people.personRecordView.showLess")
            : unlisted > 0
              ? t("web.people.personRecordView.showMore")
              : t("web.people.personRecordView.showCount", {
                  count: agents.length - agentsShown,
                })}
        </Button>
      )}
      {children}
    </section>
  );
}

function Record({
  namespace,
  member,
  factsFromHost = [],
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
  resumed,
  ...suppliedNavigation
}: PersonRecordViewProps) {
  const t = useTranslations();
  const questionPhone = usePhonePreference() === true;
  const format = useFormats();
  const noAnswer = t("web.people.personRecordView.noAnswer");
  const frameBase = useContext(FrameWebBase);
  const viewer = useContext(FrameContext)?.frame.viewer;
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
  const writing = useRef(false);
  const [pickerOpen, setPickerOpen] = useState(false);
  const [phonePickerRoot, setPhonePickerRoot] = useState<HTMLElement>();
  const [operation, setOperation] = useState(initialOperation);
  const [appliedResume, setAppliedResume] = useState<string>();
  const [roleReceipt, setRoleReceipt] = useState<RoleReceipt>();
  if (resumed && resumed.id !== appliedResume) {
    setAppliedResume(resumed.id);
    setOperation(resumed.operation);
    if (
      resumed.operation.kind === "done" &&
      resumed.operation.intent.kind === "role"
    ) {
      setRoleReceipt({
        from: resumed.operation.intent.from,
        role: resumed.operation.intent.to,
      });
    }
  }
  const suppliedRole = memberRole(member, roles);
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
    ? releasedRoles(roles, navigation.released).find(
        ({ id }) => id === unsentRole.to,
      )
    : undefined;
  const invalidPreview =
    unsentRole &&
    (unsentRole.from !== suppliedRole || !unsentOption || !canManage);
  // A stale frame can carry the pre-write role even after a ready read catches up.
  const readyRole =
    roleReceipt &&
    availability === "ready" &&
    (roleReceipt.readyRole !== undefined || suppliedRole !== roleReceipt.from)
      ? suppliedRole
      : roleReceipt?.readyRole;
  if (roleReceipt && readyRole !== roleReceipt.readyRole)
    setRoleReceipt({ ...roleReceipt, readyRole });
  const active = invalidPreview ? undefined : operation;
  if (operation && !active) setOperation(undefined);
  const currentRole = readyRole ?? roleReceipt?.role ?? suppliedRole;
  const self = member.id === viewerId;
  const done = active?.kind === "done" ? active.intent.kind : undefined;
  const removed = Boolean(member.removed_at || done === "removal");
  const canEdit = Boolean(canManage && !removed);
  const canStart = canEdit && availability === "ready";
  const canDepart = (canManage || self) && !removed && availability === "ready";
  const departureAction = t(
    self
      ? "web.people.personRecordView.leaveAction"
      : "web.people.personRecordView.removeAction",
  );
  const viaCore = (to: string): to is CoreOrgRole =>
    coreRole(currentRole) && coreRole(to);
  const person = {
    id: member.id,
    name: peopleText(t, member.name),
    organization: peopleText(t, namespace.name),
    current: currentRole,
    self,
  };
  const departureTitle = self
    ? t("web.people.memberEffects.leaveOrganization", {
        organization: `\u2068${person.organization}\u2069`,
      })
    : t("web.people.memberEffects.removeFrom", {
        name: `\u2068${person.name}\u2069`,
      });
  const roleOptions = releasedRoles(roles, navigation.released)
    .map((option) => displayRoleOption(t, option))
    .filter(
      ({ id }) =>
        id === currentRole ||
        (viaCore(id) ? roleChange?.core : roleChange?.host),
    );
  const outcome = active?.kind === "outcome" ? active : undefined;
  const locked =
    outcome?.outcome.kind === "unknown" ||
    (active?.kind === "role" && active.outcome?.kind === "unknown") ||
    (active?.kind === "removal" && active.outcome?.kind === "unknown");
  const roleChecking =
    active?.kind === "loading" && active.intent.kind === "role";
  const roleRunning = roleChecking || active?.kind === "saving";
  const removalChecking =
    active?.kind === "loading" && active.intent.kind === "removal";
  const removalPending =
    active?.kind === "removal" && active.outcome?.kind === "pending";
  const hasOtherRole = roleOptions.some(({ id }) => id !== currentRole);
  const waitingSelfRefresh = Boolean(
    self && roleReceipt && roleReceipt.readyRole === undefined,
  );
  const canPick =
    canStart && !waitingSelfRefresh && (hasOtherRole || locked || roleRunning);
  const wasAbleToPickRef = useRef(canPick);
  useEffect(() => {
    if (self && wasAbleToPickRef.current && !canPick) {
      title.current?.focus({ preventScroll: true });
    }
    wasAbleToPickRef.current = canPick;
  }, [canPick, self]);
  if (!canPick && pickerOpen) setPickerOpen(false);
  const back = peopleHref("members", { namespace: namespace.slug }, navigation);
  const registry =
    canReadRegistry &&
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
  ) {
    if (writing.current || locked) return;
    writing.current = true;
    const { intent } = current;
    if (current.kind === "saving") {
      setOperation(current);
    } else {
      replace(current, { ...current, sent: true, outcome: undefined });
    }
    const result = await answer(run);
    if (result.preview) {
      const next: RoleChange = result.preview;
      if (current.kind === "role") {
        replace(current, {
          ...current,
          sent: false,
          outcome: undefined,
          previewChanged: true,
          change: next,
          impact: roleImpact(member, next),
        });
      }
    } else if (result.outcome) {
      if (current.kind === "role") {
        replace(current, {
          ...current,
          sent: false,
          previewChanged: undefined,
          outcome: result.outcome,
        });
      } else {
        replace(current, {
          kind: "outcome",
          intent,
          outcome: result.outcome,
          sent: true,
        });
      }
    } else {
      setRoleReceipt({
        from: intent.from,
        role: result.role ?? intent.to,
        canUndo: current.kind === "saving",
      });
      replace(current, { kind: "done", intent });
    }
    writing.current = false;
  }

  async function pickRole(to: string) {
    const option = roles.find(({ id }) => id === to);
    if (
      !canPick ||
      !roleChange ||
      locked ||
      writing.current ||
      to === currentRole ||
      !option ||
      !roleOptions.some(({ id }) => id === to)
    )
      return;
    const intent: RoleIntent = { kind: "role", from: suppliedRole, to };
    const { core, host } = roleChange;
    if (viaCore(to)) {
      if (!core) return;
      const saving = { kind: "saving", intent } as const;
      await changeRole(saving, async () => {
        const result = await core(target, to);
        if ("refusal" in result)
          return {
            ...result,
            messageKey:
              result.messageKey ??
              (result.refusal
                ? undefined
                : "web.people.personRecordView.roleFailed"),
          };
        return result.person.id === target.personId
          ? { role: result.person.role }
          : {
              refusal: "",
              messageKey: "web.people.personRecordView.theMembersRoleCouldntBe",
            };
      });
      return;
    }
    if (!host) return;
    const loading = { kind: "loading", intent, option: { ...option } } as const;
    const failed: MemberOperation = {
      kind: "outcome",
      intent,
      option: loading.option,
      outcome: {
        kind: "failed",
        messageKey: "web.people.personRecordView.couldntCheckWhatThisRole",
      },
    };
    setOperation(loading);
    try {
      const result = await host(target, to, false);
      if ("refusal" in result) {
        replace(loading, {
          ...failed,
          outcome: {
            kind: "refused",
            message: result.refusal,
            messageKey: result.messageKey,
            values: result.values,
          },
        });
        return;
      }
      if (result.applied) {
        replace(loading, failed);
        return;
      }
      replace(loading, {
        kind: "role",
        intent,
        option: loading.option,
        change: result,
        impact: roleImpact(member, result),
        confirm: async () => {
          const receipt = await host(target, to, true);
          if ("refusal" in receipt) return receipt;
          return receipt.applied ? { role: to } : { preview: receipt };
        },
      });
    } catch {
      replace(loading, failed);
    }
  }

  async function previewRemoval() {
    if (
      !canDepart ||
      !removal ||
      locked ||
      roleRunning ||
      removalChecking ||
      writing.current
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
          ? { kind: "refused", message: impact.refusal }
          : undefined,
        confirm: async () => {
          const receipt = await confirm(target);
          return "refusal" in receipt || "impact" in receipt ? receipt : {};
        },
      });
    } catch {
      replace(loading, {
        kind: "outcome",
        intent,
        outcome: {
          kind: "failed",
          messageKey: "web.people.personRecordView.couldntCheckWhatThisRemoval",
        },
      });
    }
  }

  async function confirmRemoval(review: RemovalReview) {
    if (writing.current || locked || review.outcome?.kind === "pending")
      return false;
    writing.current = true;
    const { intent } = review;
    replace(review, { ...review, outcome: { kind: "pending" } });
    const { outcome, impact } = await answer(review.confirm);
    if (impact) {
      replace(review, {
        ...review,
        impact,
        previewChanged: true,
        outcome: impact.refusal
          ? { kind: "refused", message: impact.refusal }
          : undefined,
      });
    } else if (outcome) {
      replace(review, { ...review, previewChanged: undefined, outcome });
    } else {
      replace(review, { kind: "done", intent });
    }
    writing.current = false;
    return !outcome && !impact;
  }

  const roleReview =
    active?.kind === "role" && (active.sent || (canStart && roleChange?.host))
      ? active
      : undefined;
  const selectedRole = roleReview
    ? (roleOptions.find(({ id }) => id === roleReview.intent.to) ??
      (roleReview.sent && roleReview.option
        ? displayRoleOption(t, roleReview.option)
        : undefined))
    : undefined;
  const removalReview =
    active?.kind === "removal" &&
    (active.outcome?.kind === "pending" ||
      active.outcome?.kind === "unknown" ||
      (canDepart && removal))
      ? active
      : undefined;
  const roleOutcome = outcome?.intent.kind === "role" ? outcome : undefined;
  const retryRole =
    roleOutcome?.intent.kind === "role" ? roleOutcome.intent.to : undefined;
  const canRetryRole = canPick && retryRole !== undefined;
  function retryRoleChange() {
    if (retryRole === undefined) return;
    picker.current?.focus();
    if (roleOutcome?.retry) roleOutcome.retry();
    else void pickRole(retryRole);
  }
  const removalOutcome =
    outcome?.intent.kind === "removal" ? outcome.outcome : undefined;
  const roleValue = removed
    ? t("web.people.personRecordView.formerMember")
    : peopleText(t, roleLabel(roles, currentRole));
  const roleLabelForPerson = t("web.people.personRecordView.roleFor", {
    self: self ? "yes" : "no",
    name: `\u2068${person.name}\u2069`,
    role: roleValue,
  });
  const roleSaved = (
    <span role="status">
      {done === "role" &&
        (!roleReceipt || currentRole === roleReceipt.role) && (
          <span className={styles.saved}>
            <Icon icon={Check} /> {t("web.people.personRecordView.saved")}
            {canPick &&
              roleReceipt?.canUndo &&
              roleReceipt.from !== currentRole &&
              roleOptions.some(({ id }) => id === roleReceipt.from) &&
              !roleRunning &&
              !locked && (
                <Button
                  size="sm"
                  variant="ghost"
                  type="button"
                  onClick={() => {
                    picker.current?.focus({ preventScroll: true });
                    void pickRole(roleReceipt.from);
                  }}
                >
                  {t("web.people.personRecordView.undo")}
                </Button>
              )}
          </span>
        )}
    </span>
  );
  const roleProblem = (
    <OutcomeLine
      outcome={memberOutcome(t, roleOutcome?.outcome)}
      onRetry={canRetryRole ? retryRoleChange : undefined}
      action={
        canRetryRole &&
        roleOutcome?.option &&
        !roleOutcome.sent &&
        roleOutcome.outcome.kind === "refused"
          ? {
              label: t("web.people.personRecordView.tryAgain"),
              onClick: retryRoleChange,
            }
          : undefined
      }
    />
  );
  function openPhonePicker() {
    // The shell header and dock sit above the record's stacking context.
    setPhonePickerRoot(picker.current?.ownerDocument.body);
    setPickerOpen(true);
  }
  const roleRow = phone ? (
    <>
      <SettingsRows>
        <SettingsRow
          ref={(row: HTMLDivElement | null) => {
            picker.current = row?.querySelector("button") ?? null;
          }}
          label={t("web.people.personRecordView.role")}
          value={
            <>
              <bdi>{roleValue}</bdi> {roleRunning && <Spinner />}
            </>
          }
          {...(canPick && {
            onActivate: openPhonePicker,
            activateDisabled: roleRunning,
          })}
        />
      </SettingsRows>
      {roleSaved}
      {roleProblem}
    </>
  ) : (
    <FactList
      variant="sheet"
      valueStyle="plain"
      className={styles.roleSheet}
      facts={[
        {
          label: t("web.people.personRecordView.role"),
          value: (
            <span className={styles.roleFact}>
              <span className={styles.roleChoice}>
                {roleSaved}
                {canPick ? (
                  <RolePicker
                    ref={picker}
                    person={person}
                    roles={roleOptions}
                    trigger={
                      !roleOptions.some(({ id }) => id === currentRole)
                        ? (props) => (
                            <Button
                              {...props}
                              variant="ghost"
                              size="sm"
                              aria-label={roleLabelForPerson}
                            >
                              {roleValue}
                            </Button>
                          )
                        : undefined
                    }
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
              </span>
              {roleProblem}
            </span>
          ),
        },
      ]}
    />
  );
  const membershipFacts = [
    {
      label: t("web.people.personRecordView.joined"),
      value: memberDate(member.added_at, format),
    },
    {
      label: t("web.people.personRecordView.username"),
      value: <bdi>{member.username}</bdi>,
    },
    ...factsFromHost.flatMap(({ label, values }) =>
      values[member.id]
        ? [{ label, value: <bdi>{values[member.id]}</bdi> }]
        : [],
    ),
    ...(member.removed_at
      ? [
          {
            label: member.left
              ? t("web.people.personRecordView.left")
              : t("web.people.personRecordView.removed"),
            value: memberDate(member.removed_at, format),
          },
        ]
      : []),
  ];

  const roleDirections = roleReview
    ? roleChangeDirections(roleReview.change)
    : undefined;
  const showRoleReturns = Boolean(roleDirections?.raised);
  const showRolePasses = Boolean(
    roleDirections?.lowered &&
    roleReview &&
    roleReview.change.preview.length > 0,
  );
  const effectLines = roleReview
    ? roleReview.change.preview.flatMap((effect) => {
        const goals =
          effect.kind === "space" ? effect.goals.length : effect.goals;
        const { requests, lines } = effect;
        if (!goals && !requests) return lines;
        const counts = [
          goals > 0 && `${String(goals)} ${goals === 1 ? "goal" : "goals"}`,
          requests > 0 &&
            `${String(requests)} ${requests === 1 ? "request" : "requests"}`,
        ].filter(Boolean);
        const place =
          effect.kind === "private_spaces"
            ? ` in ${String(effect.spaces)} ${effect.spaces === 1 ? "private space" : "private spaces"}`
            : "";
        const summary = `${counts.join(" and ")}${place} ${goals + requests === 1 ? "passes" : "pass"} on.`;
        return lines.filter((line) => line !== summary);
      })
    : [];
  const hasRoleEffects =
    showRolePasses ||
    Boolean(
      showRoleReturns && roleReview && roleReview.change.preview.length > 0,
    );
  const accessLines = new Set(roleReview?.change.access ?? []);
  const allHostLines = roleReview
    ? [
        ...new Set(
          hasRoleEffects
            ? roleReview.change.hostLines
            : [...roleReview.change.hostLines, ...effectLines],
        ),
      ].filter((line) => !accessLines.has(line))
    : [];
  const roleHostLines =
    allHostLines.length > 0 ? (
      <div className={styles.effectLines}>
        {allHostLines.map((line, index) => (
          <p key={`${String(index)}:${line}`}>{peopleText(t, line)}</p>
        ))}
      </div>
    ) : undefined;
  let rolePassGoals = 0;
  let rolePassRequests = 0;
  let rolePassSpaces = 0;
  if (roleReview && roleDirections?.lowered) {
    for (const effect of roleReview.change.preview) {
      if (effect.kind === "space") {
        rolePassGoals += effect.goals.length;
        rolePassRequests += effect.requests;
        if (effect.goals.length > 0 || effect.requests > 0) rolePassSpaces += 1;
      } else {
        rolePassGoals += effect.goals;
        rolePassRequests += effect.requests;
        if (effect.goals > 0 || effect.requests > 0) {
          rolePassSpaces += effect.spaces;
        }
      }
    }
  }
  const rolePassFacts =
    rolePassGoals > 0 || rolePassRequests > 0
      ? ([
          [
            t("web.people.roleChange.passSummary", {
              goals: rolePassGoals,
              requests: rolePassRequests,
            }),
            t("web.people.roleChange.passToOwners", {
              spaces: Math.max(1, rolePassSpaces),
            }),
            "role-handoffs",
          ],
        ] as const)
      : undefined;
  const rolePassPhoneSummary =
    rolePassGoals > 0 || rolePassRequests > 0
      ? t("web.people.roleChange.passPhoneSummary", {
          goals: rolePassGoals,
          requests: rolePassRequests,
          spaces: Math.max(1, rolePassSpaces),
        })
      : undefined;
  const roleNowContent =
    roleReview && roleDirections
      ? roleReview.change.access?.length
        ? peopleText(t, roleReview.change.access.join("\n"))
        : roleDirections.raised && !roleDirections.lowered
          ? t("web.people.roleChange.restoredAccess", {
              self: self ? "yes" : "no",
              name: `\u2068${firstName(person.name)}\u2069`,
            })
          : undefined
      : undefined;
  const sponsored =
    !removed && (member.agents > 0 || member.sponsoredAgents.length > 0);
  const agentsRow = sponsored && (
    <Disclosure
      className={styles.recordRow}
      disabled={!registry && member.sponsoredAgents.length === 0}
    >
      <DisclosureTrigger
        className={styles.recordTrigger}
        variant={phone ? "line" : "detail"}
      >
        {t.rich("web.people.personRecordView.agents", {
          count: Math.max(member.agents, member.sponsoredAgents.length),
          total: (chunks) => (
            <span className={styles.recordCount}>{chunks}</span>
          ),
        })}
      </DisclosureTrigger>
      <DisclosurePanel>
        <div className={styles.recordContent}>
          <SponsoredAgents member={member}>
            {registry && (
              <Link
                className={styles.registryLink}
                href={registry}
                onClick={(event) => {
                  followPeopleLink(event, registry, navigation.onNavigate);
                }}
              >
                {t("web.people.personRecordView.seeAgentsInTheRegistry")}
              </Link>
            )}
          </SponsoredAgents>
        </div>
      </DisclosurePanel>
    </Disclosure>
  );
  const detailsRow = (
    <Disclosure className={styles.recordRow}>
      <DisclosureTrigger
        className={styles.recordTrigger}
        variant={phone ? "line" : "detail"}
      >
        {t("web.people.personRecordView.details")}
      </DisclosureTrigger>
      <DisclosurePanel>
        <div className={styles.recordContent}>
          <FactList
            facts={membershipFacts}
            variant="detail"
            valueStyle="plain"
            phone={phone}
          />
        </div>
      </DisclosurePanel>
    </Disclosure>
  );
  const showRecord = availability === "ready" || availability === "stale";
  const Title = phone ? "h1" : "h2";

  return (
    <section
      ref={section}
      tabIndex={-1}
      className={styles.pane}
      data-phone={phone || undefined}
      aria-labelledby={showRecord ? titleId : undefined}
      aria-label={
        showRecord ? undefined : t("web.people.personRecordView.member")
      }
    >
      <header
        className={styles.paneTitle}
        data-phone-header={phone ? "" : undefined}
      >
        {back && (
          <Link
            ref={backLink}
            href={back}
            data-member-back=""
            className={styles.back}
            onClick={(event) => {
              followPeopleLink(event, back, navigation.onNavigate);
            }}
          >
            <Icon icon={ArrowLeft} />{" "}
            {phone ? (
              <VisuallyHidden>
                {t("web.people.personRecordView.backToMembers")}
              </VisuallyHidden>
            ) : (
              t("web.people.personRecordView.backToMembers")
            )}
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
            {!phone && (
              <PersonFace name={member.name} photo={member.photo} size="lg" />
            )}
            <span>
              <bdi>{person.name}</bdi>
              {self && <small>{t("web.people.personRecordView.you")}</small>}
            </span>
          </Title>
        )}
        {showRecord && phone && canDepart && removal && (
          <Menu presentation="sheet">
            <MenuTrigger
              ref={remove}
              render={
                <IconButton
                  icon={Ellipsis}
                  label={t("web.people.personRecordView.actions")}
                />
              }
            />
            <MenuContent aria-label={t("web.people.personRecordView.actions")}>
              <MenuItem
                disabled={locked || roleRunning || removalPending}
                onSelect={() => void previewRemoval()}
              >
                {departureAction}
              </MenuItem>
            </MenuContent>
          </Menu>
        )}
      </header>
      <div className={styles.paneBody}>
        {availability === "loading" ? (
          <RecordLoading />
        ) : availability === "failed" ? (
          <OutcomeLine
            outcome={{
              kind: "failed",
              message: t(
                "web.people.personRecordView.couldntLoadThisPersonsRecord",
              ),
            }}
            onRetry={() => {
              (backLink.current ?? section.current)?.focus();
              if (onRetry) onRetry();
              else window.location.reload();
            }}
          />
        ) : (
          <>
            {availability === "stale" ? (
              <div className={styles.recordNotice}>
                <OfflineNotice onRetry={onRetry} />
              </div>
            ) : (
              // Beside the roster, the roster's page has the notice.
              phone && <FrameOfflineNotice />
            )}
            <div role="status" className={styles.recordNotice}>
              {done === "removal" && (
                <Notice tone="success">
                  {t.rich("web.people.personRecordView.wasRemoved", {
                    person: person.name,
                    name: (chunks) => <bdi>{chunks}</bdi>,
                  })}
                </Notice>
              )}
            </div>
            {phone ? (
              <>
                <SettingsTray cardSize="tight">
                  {roleRow}
                  {agentsRow}
                </SettingsTray>
                <SettingsTray
                  cardSize="tight"
                  trayClassName={styles.detailsTray}
                >
                  {detailsRow}
                </SettingsTray>
              </>
            ) : (
              <div>
                {roleRow}
                {agentsRow}
                {detailsRow}
              </div>
            )}
            {((canDepart && removal) || removalOutcome) && (
              <div className={styles.remove}>
                <OutcomeLine
                  outcome={memberOutcome(t, removalOutcome)}
                  onRetry={
                    canDepart && removal
                      ? () => {
                          remove.current?.focus();
                          if (outcome?.retry) outcome.retry();
                          else void previewRemoval();
                        }
                      : undefined
                  }
                />
                {!phone && canDepart && removal && (
                  <SidePanelActions
                    inlineWithoutPanel
                    other={
                      <Button
                        className={styles.removeAction}
                        ref={remove}
                        type="button"
                        disabled={locked || roleRunning || removalPending}
                        focusableWhenDisabled
                        loading={removalChecking}
                        onClick={() => void previewRemoval()}
                      >
                        {departureAction}
                      </Button>
                    }
                  />
                )}
              </div>
            )}
          </>
        )}
      </div>
      {showRecord &&
        phone &&
        phonePickerRoot &&
        createPortal(
          <RolePickerFullScreen
            open={pickerOpen}
            onOpenChange={setPickerOpen}
            person={person}
            roles={roleOptions}
            lockedReason={locked ? noAnswer : undefined}
            onRoleChange={(id) => {
              void pickRole(id);
            }}
            finalFocus={() => picker.current ?? title.current}
          />,
          phonePickerRoot,
        )}
      {showRecord && roleReview && selectedRole && (
        <RoleImpactDialog
          open
          presentation={questionPhone ? "sheet" : "dialog"}
          person={person}
          impact={{
            ...roleReview.impact,
            agents: roleReview.impact.agents.map((agent) => ({
              ...agent,
              name: peopleText(t, agent.name),
            })),
          }}
          nowContent={roleNowContent}
          passFacts={rolePassFacts}
          passSummary={rolePassPhoneSummary}
          consequences={roleHostLines}
          notice={
            roleReview.previewChanged || roleReview.outcome ? (
              <div className={styles.removalAnswer}>
                {roleReview.previewChanged && (
                  <Notice tone="warning">
                    {t("web.people.roleChange.previewChanged")}
                  </Notice>
                )}
                <OutcomeLine outcome={memberOutcome(t, roleReview.outcome)} />
              </div>
            ) : undefined
          }
          showStops={Boolean(roleDirections?.stopsAgents)}
          showPasses={showRolePasses}
          passesContent={
            showRolePasses ? (
              <RoleChangeEffects change={roleReview.change} part="spaces" />
            ) : undefined
          }
          returnsContent={
            showRoleReturns && roleReview.change.preview.length > 0 ? (
              <RoleChangeEffects change={roleReview.change} part="spaces" />
            ) : undefined
          }
          confirmDisabled={roleReview.outcome?.kind === "unknown"}
          confirmLoading={Boolean(roleReview.sent)}
          dismissible={!roleReview.sent}
          currentLabel={roleValue}
          option={selectedRole}
          finalFocus={() => picker.current ?? title.current}
          onOpenChange={(open, details) => {
            if (open || details.reason === "action" || roleReview.sent) return;
            replace(
              roleReview,
              roleReview.outcome?.kind === "unknown"
                ? {
                    kind: "outcome",
                    intent: roleReview.intent,
                    outcome: roleReview.outcome,
                    sent: true,
                  }
                : undefined,
            );
          }}
          onConfirm={() => changeRole(roleReview, roleReview.confirm)}
        />
      )}
      {showRecord && removalChecking && (
        <ConfirmDialog
          open
          presentation={questionPhone ? "sheet" : "dialog"}
          layout={self ? "membership-departure" : undefined}
          closeInHeader={self}
          tone="danger"
          title={departureTitle}
          consequences={
            <div
              role="status"
              aria-label={t("web.people.memberEffects.checkingLabel")}
              aria-busy="true"
              className={styles.loadingPreview}
            >
              <Skeleton />
              <Skeleton />
              <Skeleton />
            </div>
          }
          cancelLabel={t(
            self && questionPhone
              ? "web.people.memberEffects.close"
              : "web.people.memberEffects.keepName",
          )}
          confirmLabel={t(
            self
              ? "web.people.memberEffects.leave"
              : "web.people.memberEffects.removeName",
          )}
          confirmDisabled
          confirmLoading={active.resumed || undefined}
          dismissible={!active.resumed}
          finalFocus={() => remove.current ?? title.current}
          onOpenChange={(open, details) => {
            if (!open && details.reason !== "action" && !active.resumed) {
              replace(active, undefined);
            }
          }}
        />
      )}
      {showRecord &&
        active?.kind === "outcome" &&
        active.intent.kind === "removal" &&
        active.outcome.kind === "failed" && (
          <ConfirmDialog
            open
            presentation={questionPhone ? "sheet" : "dialog"}
            layout={self ? "membership-departure" : undefined}
            closeInHeader={self}
            title={departureTitle}
            description={t("web.people.memberEffects.previewFailedSentence")}
            cancelLabel={t(
              self && questionPhone
                ? "web.people.memberEffects.close"
                : "web.people.memberEffects.keepName",
            )}
            confirmLabel={t("web.people.memberEffects.tryAgain")}
            finalFocus={() => remove.current ?? title.current}
            onConfirm={() => {
              if (active.retry) active.retry();
              else void previewRemoval();
              return false;
            }}
            onOpenChange={(open, details) => {
              if (!open && details.reason !== "action") {
                if (active.dismiss) active.dismiss();
                replace(active, undefined);
              }
            }}
          />
        )}
      {showRecord && removalReview && (
        <MemberEffects
          phone={questionPhone}
          viewerId={viewerId}
          viewer={viewer}
          name={person.name}
          leavingOrganization={self ? person.organization : undefined}
          photo={member.photo}
          namespaceSlug={namespace.slug}
          webBase={navigation.webBase}
          impact={
            isReleased("webhooks", navigation.released)
              ? removalReview.impact
              : { ...removalReview.impact, webhooks: undefined }
          }
          outcome={memberOutcome(t, removalReview.outcome)}
          previewChanged={removalReview.previewChanged}
          finalFocus={() => remove.current ?? title.current}
          onClose={() => {
            const { intent, outcome } = removalReview;
            replace(
              removalReview,
              outcome?.kind === "unknown"
                ? { kind: "outcome", intent, outcome }
                : undefined,
            );
          }}
          onConfirm={() => confirmRemoval(removalReview)}
        />
      )}
    </section>
  );
}
