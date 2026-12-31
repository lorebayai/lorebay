"use client";

import { personInitials } from "../../shared/person-initials";
import { useTranslations } from "#translator";
import { Bot, ChevronRight, Copy, Ellipsis, Lock, X } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Avatar, AvatarFallback } from "../../../primitives/avatar";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "../../../primitives/menu";
import { nativeFocusOriginProps } from "../../../styles/focus-origin";
import {
  RolePicker,
  roleLabel,
  type MemberRoleOption,
  type RoleImpactFor,
  type RolePickerPerson,
} from "../role-picker";
import { type Member, type MemberRosterVariant } from "./member-types";
import styles from "./member-row.module.css";

export type MemberRowProps = {
  member: Member;
  organization: string;
  self?: boolean;
  variant: MemberRosterVariant;
  roles: readonly MemberRoleOption[];
  canManage?: boolean;
  impactFor?: RoleImpactFor;
  end?: ReactNode;
  onRoleChange?: (role: string) => void;
  onCopy?: () => void;
  onRemove?: () => void;
  onOpenSheet?: () => void;
  sheetOpen?: boolean;
};

export function MemberAvatar({
  name,
  large,
}: {
  name: string;
  large?: boolean;
}) {
  return (
    <Avatar size={large ? "lg" : "md"} aria-hidden="true">
      <AvatarFallback>{personInitials(name, 1)}</AvatarFallback>
    </Avatar>
  );
}

export function MemberName({ person }: { person: RolePickerPerson }) {
  const t = useTranslations();
  return (
    <>
      <bdi>{person.name}</bdi>
      {person.self && (
        <span className={styles.you}>{t("ui.people.memberRow.you")}</span>
      )}
    </>
  );
}

function AgentCount({ count }: { count: number }) {
  const t = useTranslations();
  return (
    <span className={styles.agents} data-empty={count === 0}>
      <Icon icon={Bot} className={styles.smallIcon} />
      {t.rich("ui.people.memberRow.agentCount", {
        count,
        number: (chunks) => <span>{chunks}</span>,
        label: (chunks) => <span className={styles.agentLabel}>{chunks}</span>,
      })}
    </span>
  );
}

function MoreActions({
  person,
  lockedReason,
  onCopy,
  onRemove,
}: Pick<MemberRowProps, "onCopy" | "onRemove"> & {
  person: RolePickerPerson;
  lockedReason?: string;
}) {
  const t = useTranslations();
  const removeAfterClose = useRef<(() => void) | undefined>(undefined);
  const canRemove = !!onRemove && !lockedReason;

  useLayoutEffect(
    () => () => {
      // A closing menu can outlive the permission or member it opened for.
      removeAfterClose.current = undefined;
    },
    [canRemove, person.id, person.organization],
  );

  if (!onCopy && !onRemove) return null;
  const label = t("ui.people.memberRow.moreFor", {
    self: person.self ? "yes" : "no",
    name: `\u2068${person.name}\u2069`,
  });
  const removalLabel = person.self
    ? t("ui.people.memberRow.leave", {
        organization: `\u2068${person.organization}\u2069`,
      })
    : t("ui.people.memberRow.remove", {
        organization: `\u2068${person.organization}\u2069`,
      });

  return (
    <Menu
      presentation="popover"
      modal={false}
      onOpenChangeComplete={(open) => {
        const remove = removeAfterClose.current;
        if (open || !remove) return;
        // An instant close can finish inside the event that changes permission.
        queueMicrotask(() => {
          if (removeAfterClose.current !== remove) return;
          removeAfterClose.current = undefined;
          remove();
        });
      }}
    >
      <MenuTrigger
        render={<IconButton icon={Ellipsis} label={label} />}
        data-member-action="more"
      />
      <MenuContent align="end" aria-label={label} className={styles.menu}>
        {onCopy && (
          <MenuItem onSelect={onCopy}>
            <Icon icon={Copy} />
            {t("ui.people.memberRow.copyEmail")}
          </MenuItem>
        )}
        {(onRemove || lockedReason) && (
          <>
            {onCopy && <MenuSeparator />}
            <MenuItem
              disabled={!canRemove}
              variant="danger"
              onSelect={() => {
                if (canRemove) removeAfterClose.current = onRemove;
              }}
            >
              <Icon icon={X} />
              <span className={styles.menuLabel}>
                {removalLabel}
                {lockedReason && (
                  <small className={styles.reason}>{lockedReason}</small>
                )}
              </span>
            </MenuItem>
          </>
        )}
      </MenuContent>
    </Menu>
  );
}

function MemberRoleControl({
  person,
  roles,
  impactFor,
  onRoleChange,
}: Pick<MemberRowProps, "roles" | "impactFor"> & {
  person: RolePickerPerson;
  onRoleChange: (role: string) => void;
}) {
  const [roleOpen, setRoleOpen] = useState(false);
  return (
    <RolePicker
      person={person}
      roles={roles}
      impactFor={impactFor}
      open={roleOpen}
      onOpenChange={setRoleOpen}
      onRoleChange={(role) => {
        setRoleOpen(false);
        onRoleChange(role);
      }}
    />
  );
}

/** The table form renders a row for the Members table body; the phone form renders a list item. */
export function MemberRow(props: MemberRowProps) {
  const t = useTranslations();
  const {
    member,
    organization,
    self,
    variant,
    canManage,
    roles,
    impactFor,
    end,
    onRoleChange,
    onOpenSheet,
    sheetOpen,
  } = props;
  const canChangeRole = canManage && !member.roleLock && onRoleChange;
  const label = roleLabel(roles, member.role);
  const lockedReason = member.roleLock;
  const person = {
    id: member.id,
    name: member.name,
    organization,
    current: member.role,
    self,
  };
  const identity = (
    <span className={styles.identity}>
      <span className={styles.name}>
        <MemberName person={person} />
      </span>
      {member.email && <span className={styles.email}>{member.email}</span>}
    </span>
  );

  if (variant === "phone") {
    return (
      <li className={styles.phoneItem} data-member-id={member.id}>
        <button
          {...nativeFocusOriginProps}
          className={styles.phoneRow}
          type="button"
          aria-haspopup="dialog"
          aria-expanded={sheetOpen}
          onClick={onOpenSheet}
          data-member-action="sheet"
        >
          <MemberAvatar name={member.name} />
          <span className={styles.phoneName}>
            <MemberName person={person} />
          </span>
          <span className={styles.phoneRole}>{label}</span>
          <Icon icon={ChevronRight} className={styles.rowChevron} />
        </button>
        {end != null && <div className={styles.rowEnd}>{end}</div>}
      </li>
    );
  }

  return (
    <tr className={styles.tableRow} role="row" data-member-id={member.id}>
      <td className={styles.personCell} role="cell">
        <MemberAvatar name={member.name} />
        {identity}
      </td>
      <td
        className={styles.roleCell}
        role="cell"
        data-editable={!!canChangeRole}
      >
        {canChangeRole ? (
          <MemberRoleControl
            person={person}
            roles={roles}
            impactFor={impactFor}
            onRoleChange={canChangeRole}
          />
        ) : (
          <>
            <span className={styles.fixedRole}>
              {label}
              {lockedReason && (
                <Icon icon={Lock} className={styles.smallIcon} />
              )}
            </span>
            {lockedReason && (
              <small className={styles.reason}>{lockedReason}</small>
            )}
          </>
        )}
      </td>
      <td className={styles.agentsCell} role="cell">
        <AgentCount count={member.agents} />
      </td>
      <td className={styles.joinedCell} role="cell">
        <span className={styles.joinedLabel}>
          {t("ui.people.memberRow.joined")}
        </span>
        {member.joined}
      </td>
      <td className={styles.actionsCell} role="cell">
        <MoreActions
          person={person}
          lockedReason={lockedReason}
          onCopy={member.email ? props.onCopy : undefined}
          onRemove={props.onRemove}
        />
        {end != null && <div className={styles.rowEnd}>{end}</div>}
      </td>
    </tr>
  );
}
