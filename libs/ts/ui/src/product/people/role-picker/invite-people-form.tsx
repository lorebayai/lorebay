"use client";

import { useId, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Field, FieldDescription, FieldLabel } from "../../../primitives/field";
import { Input } from "../../../primitives/input";
import { RolePickerRadios } from "./role-picker";
import type { MemberRoleOption } from "./roles";
import styles from "./role-picker.module.css";

export type InvitePeopleFormProps = {
  organization: string;
  heading?: ReactNode;
  /** Uses a surrounding dialog or sheet title in place of the form's heading. */
  headingId?: string;
  roles: readonly MemberRoleOption[];
  variant?: "desktop" | "phone";
  emails: string;
  onEmailsChange: (emails: string) => void;
  role: string;
  onRoleChange: (role: string) => void;
  sending?: boolean;
  onSend: (people: { emails: string[]; role: string }) => void;
  onCancel: () => void;
};

export function InvitePeopleForm({
  organization,
  heading,
  headingId,
  roles,
  variant = "desktop",
  emails,
  onEmailsChange,
  role,
  onRoleChange,
  sending = false,
  onSend,
  onCancel,
}: InvitePeopleFormProps) {
  const id = useId();
  const entries = emails.split(/[\s,;]+/u).filter(Boolean);
  const isEmail = (entry: string) => /^[^@\s]+@[^@\s]+\.[^@\s]+$/u.test(entry);
  const addresses = entries.filter(isEmail);
  const invalid = entries.filter((entry) => !isEmail(entry));
  const count = addresses.length;
  const availableRole = roles.some(({ id }) => id === role);
  const blockedReason =
    invalid.length === 1
      ? `${invalid[0] ?? ""} isn't an email`
      : invalid.length > 1
        ? `${String(invalid.length)} addresses aren't emails`
        : !count
          ? "Add an email first"
          : !availableRole
            ? "Choose a role you can assign"
            : null;

  return (
    <form
      className={styles.invite}
      data-variant={variant}
      aria-labelledby={headingId ?? `${id}-title`}
      onSubmit={(event) => {
        event.preventDefault();
        if (!sending && !blockedReason) onSend({ emails: addresses, role });
      }}
    >
      <div className={styles.inviteBody}>
        {headingId === undefined && (
          <div id={`${id}-title`}>
            {heading ?? (
              <h2 className={styles.inviteTitle}>
                Add people to {organization}
              </h2>
            )}
          </div>
        )}
        <Field>
          <FieldLabel>Emails</FieldLabel>
          <Input
            inputMode="email"
            autoComplete="off"
            spellCheck={false}
            value={emails}
            onChange={(event) => {
              onEmailsChange(event.currentTarget.value);
            }}
          />
          <FieldDescription>Separate addresses with commas</FieldDescription>
        </Field>
        <div className={styles.inviteChoices}>
          <span id={`${id}-role`} className={styles.inviteLabel}>
            Role
          </span>
          <RolePickerRadios
            variant="cards"
            label="Role"
            aria-labelledby={`${id}-role`}
            current={role}
            roles={roles}
            onRoleChange={onRoleChange}
          />
        </div>
      </div>
      <div className={styles.inviteActions}>
        {blockedReason && (
          <span className={styles.inviteWhy} id={`${id}-why`}>
            {blockedReason}
          </span>
        )}
        <Button
          type="button"
          size={variant === "phone" ? "touch" : "md"}
          onClick={onCancel}
        >
          Cancel
        </Button>
        <Button
          type="submit"
          variant="primary"
          className={styles.send}
          size={variant === "phone" ? "touch" : "md"}
          disabled={blockedReason !== null}
          focusableWhenDisabled
          loading={sending}
          aria-label={sending ? "Adding people" : undefined}
          aria-describedby={blockedReason ? `${id}-why` : undefined}
        >
          {count
            ? `Add ${String(count)} ${count === 1 ? "person" : "people"}`
            : "Add people"}
        </Button>
      </div>
    </form>
  );
}
