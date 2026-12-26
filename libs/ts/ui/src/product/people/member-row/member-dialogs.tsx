"use client";

import { useTranslations } from "#translator";
import { X } from "lucide-react";
import { ConfirmDialog } from "../../../patterns/confirm-dialog";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
} from "../../../patterns/phone-sheet";
import { AgentMark } from "../../shared/agent-mark";
import {
  RolePickerRadios,
  roleLabel,
  type MemberRoleOption,
  type RolePickerPerson,
} from "../role-picker";
import { firstName } from "../role-picker/roles";
import { roleCaption } from "../role-picker/role-picker";
import { useFormats } from "../../../format";
import { MemberAvatar, MemberName } from "./member-row";
import { type Member, type MemberRemoval } from "./member-types";
import styles from "./member-row.module.css";

export function RemovalDialog({
  member,
  person,
  kind,
  open,
  onClose,
  onClosed,
  onConfirm,
}: {
  member: Member;
  person: RolePickerPerson;
  kind: MemberRemoval;
  open: boolean;
  onClose: () => void;
  onClosed: () => void;
  onConfirm: () => void;
}) {
  const t = useTranslations();
  const first = `\u2068${firstName(member.name)}\u2069`;
  const organization = `\u2068${person.organization}\u2069`;
  const { impact } = member;
  const leaving = kind === "leave";
  const access = leaving
    ? t("ui.people.memberDialogs.leaveAccess")
    : t("ui.people.memberDialogs.removeAccess", {
        name: first,
        possessive: impact.possessive ?? t("ui.people.memberDialogs.their"),
      });
  const moreAgents = impact.moreAgents ?? 0;
  const hasEffects = !!(
    impact.agents.length ||
    moreAgents > 0 ||
    impact.passes
  );

  return (
    <ConfirmDialog
      open={open}
      presentation="dialog"
      tone="danger"
      title={
        leaving
          ? t("ui.people.memberDialogs.leaveTitle", { organization })
          : t("ui.people.memberDialogs.removeTitle", {
              name: `\u2068${member.name}\u2069`,
              organization,
            })
      }
      cancelLabel={t("ui.people.memberDialogs.keep", {
        name: leaving ? organization : first,
      })}
      confirmLabel={
        leaving
          ? t("ui.people.memberDialogs.leave", { organization })
          : t("ui.people.memberDialogs.remove", { name: first })
      }
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
      onOpenChangeComplete={(next) => {
        if (!next) onClosed();
      }}
      onConfirm={onConfirm}
      description={hasEffects ? undefined : access}
      consequences={
        hasEffects && (
          <dl className={styles.consequences}>
            <div>
              <dt>{t("ui.people.memberDialogs.now")}</dt>
              <dd>{access}</dd>
            </div>
            <div>
              <dt>{t("ui.people.memberDialogs.stops")}</dt>
              <dd>
                {impact.agents.length ? (
                  <ul className={styles.stops}>
                    {impact.agents.map(({ name, harness, tone, stops }) => (
                      <li key={name}>
                        <AgentMark
                          name={name}
                          harness={harness}
                          tone={tone}
                          nested
                        />{" "}
                        <span className={styles.stopSummary}>{stops}</span>
                      </li>
                    ))}
                    {moreAgents > 0 && (
                      <li>
                        {t("ui.people.memberDialogs.moreAgents", {
                          count: moreAgents,
                        })}
                      </li>
                    )}
                  </ul>
                ) : moreAgents > 0 ? (
                  t("ui.people.memberDialogs.agentsCount", {
                    count: moreAgents,
                  })
                ) : (
                  t("ui.people.memberDialogs.noAgents")
                )}
              </dd>
            </div>
            <div>
              <dt>{t("ui.people.memberDialogs.passes")}</dt>
              <dd>{impact.passes}</dd>
            </div>
          </dl>
        )
      }
    />
  );
}

export function MemberDetailsSheet({
  member,
  person,
  roles,
  canManage,
  open,
  onRoleChange,
  onRemove,
  onClose,
  onClosed,
  finalFocus,
}: {
  member: Member;
  person: RolePickerPerson;
  roles: readonly MemberRoleOption[];
  canManage?: boolean;
  open: boolean;
  onRoleChange: (role: string) => void;
  onRemove?: () => void;
  onClose: () => void;
  onClosed: () => void;
  finalFocus: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const format = useFormats();
  const editable = canManage && !member.roleLock;
  return (
    <PhoneSheet
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
      onOpenChangeComplete={(next) => {
        if (!next) onClosed();
      }}
    >
      <PhoneSheetContent
        initialFocus={
          editable ? '[role="radio"][aria-checked="true"]' : undefined
        }
        finalFocus={finalFocus}
        title={
          <span className={styles.sheetIdentity}>
            <MemberAvatar name={member.name} large />
            <span className={styles.identity}>
              <span>
                <MemberName person={person} />
              </span>
              {member.email && (
                <span className={styles.email}>{member.email}</span>
              )}
            </span>
          </span>
        }
      >
        <p className={styles.sheetLabel}>
          {t.rich("ui.people.memberDialogs.roleIn", {
            organization: person.organization,
            name: (chunks) => <bdi>{chunks}</bdi>,
          })}
        </p>
        {editable ? (
          <RolePickerRadios
            label={roleCaption(t, person)}
            current={member.role}
            roles={roles}
            onRoleChange={onRoleChange}
          />
        ) : (
          <div>
            <span className={styles.fixedRole}>
              {roleLabel(roles, member.role)}
            </span>
            {member.roleLock && (
              <p className={styles.reason}>{member.roleLock}</p>
            )}
          </div>
        )}
        <dl className={styles.memberFacts}>
          <div>
            <dt>{t("ui.people.memberDialogs.joined")}</dt>
            <dd>{member.joined}</dd>
          </div>
          <div>
            <dt>{t("ui.people.memberDialogs.agents")}</dt>
            <dd>{format.number(member.agents)}</dd>
          </div>
          {member.left && (
            <div>
              <dt>{t("ui.people.memberDialogs.left")}</dt>
              <dd>{member.left}</dd>
            </div>
          )}
        </dl>
        {onRemove && (
          <PhoneSheetAction variant="danger" icon={X} onClick={onRemove}>
            {person.self
              ? t("ui.people.memberDialogs.leaveOrg", {
                  organization: `\u2068${person.organization}\u2069`,
                })
              : t("ui.people.memberDialogs.removeFromOrg", {
                  organization: `\u2068${person.organization}\u2069`,
                })}
          </PhoneSheetAction>
        )}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}
