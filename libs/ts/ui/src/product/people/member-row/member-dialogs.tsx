"use client";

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
import { firstName, formatAgentCount } from "../role-picker/roles";
import { MemberAvatar, MemberName } from "./member-row";
import { memberNumber, type Member, type MemberRemoval } from "./member-types";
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
  const first = firstName(member.name);
  const { organization } = person;
  const { impact } = member;
  const leaving = kind === "leave";
  const access = leaving
    ? "You lose access. Your work stays, as a former member's."
    : `${first} loses access. ${impact.possessive ?? "Their"} work stays, as a former member's.`;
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
          ? `Leave ${organization}?`
          : `Remove ${member.name} from ${organization}?`
      }
      cancelLabel={`Keep ${leaving ? organization : first}`}
      confirmLabel={leaving ? `Leave ${organization}` : `Remove ${first}`}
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
              <dt>Now</dt>
              <dd>{access}</dd>
            </div>
            <div>
              <dt>Stops</dt>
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
                        and {memberNumber.format(moreAgents)} more agents, the
                        same
                      </li>
                    )}
                  </ul>
                ) : moreAgents > 0 ? (
                  formatAgentCount(moreAgents)
                ) : (
                  "No agents"
                )}
              </dd>
            </div>
            <div>
              <dt>Passes</dt>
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
        <p className={styles.sheetLabel}>Role in {person.organization}</p>
        {editable ? (
          <RolePickerRadios
            label={`${person.self ? "Your" : `${member.name}'s`} role in ${person.organization}`}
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
            <dt>Joined</dt>
            <dd>{member.joined}</dd>
          </div>
          <div>
            <dt>Agents</dt>
            <dd>{memberNumber.format(member.agents)}</dd>
          </div>
          {member.left && (
            <div>
              <dt>Left</dt>
              <dd>{member.left}</dd>
            </div>
          )}
        </dl>
        {onRemove && (
          <PhoneSheetAction variant="danger" icon={X} onClick={onRemove}>
            {person.self
              ? `Leave ${person.organization}…`
              : `Remove from ${person.organization}…`}
          </PhoneSheetAction>
        )}
      </PhoneSheetContent>
    </PhoneSheet>
  );
}
