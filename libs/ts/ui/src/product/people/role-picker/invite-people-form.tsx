"use client";

import { useTranslations } from "#translator";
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
  const t = useTranslations();
  const id = useId();
  const entries = emails.split(/[\s,;]+/u).filter(Boolean);
  const isEmail = (entry: string) => /^[^@\s]+@[^@\s]+\.[^@\s]+$/u.test(entry);
  const addresses = entries.filter(isEmail);
  const invalid = entries.filter((entry) => !isEmail(entry));
  const count = addresses.length;
  const availableRole = roles.some(({ id }) => id === role);
  const blockedReason =
    invalid.length === 1
      ? t("ui.people.invitePeopleForm.invalidEmail", {
          email: `\u2068${invalid[0] ?? ""}\u2069`,
        })
      : invalid.length > 1
        ? t("ui.people.invitePeopleForm.invalidEmails", {
            count: invalid.length,
          })
        : !count
          ? t("ui.people.invitePeopleForm.addEmail")
          : !availableRole
            ? t("ui.people.invitePeopleForm.chooseRole")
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
                {t.rich("ui.people.invitePeopleForm.addTo", {
                  organization,
                  name: (chunks) => <bdi>{chunks}</bdi>,
                })}
              </h2>
            )}
          </div>
        )}
        <Field>
          <FieldLabel>{t("ui.people.invitePeopleForm.emails")}</FieldLabel>
          <Input
            inputMode="email"
            autoComplete="off"
            spellCheck={false}
            value={emails}
            onChange={(event) => {
              onEmailsChange(event.currentTarget.value);
            }}
          />
          <FieldDescription>
            {t("ui.people.invitePeopleForm.separateAddressesWithCommas")}
          </FieldDescription>
        </Field>
        <div className={styles.inviteChoices}>
          <span id={`${id}-role`} className={styles.inviteLabel}>
            {t("ui.people.invitePeopleForm.role")}
          </span>
          <RolePickerRadios
            variant="cards"
            label={t("ui.people.invitePeopleForm.role")}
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
          {t("ui.people.invitePeopleForm.cancel")}
        </Button>
        <Button
          type="submit"
          variant="primary"
          className={styles.send}
          size={variant === "phone" ? "touch" : "md"}
          disabled={blockedReason !== null}
          focusableWhenDisabled
          loading={sending}
          aria-label={
            sending ? t("ui.people.invitePeopleForm.adding") : undefined
          }
          aria-describedby={blockedReason ? `${id}-why` : undefined}
        >
          {count
            ? t("ui.people.invitePeopleForm.addCount", { count })
            : t("ui.people.invitePeopleForm.addPeople")}
        </Button>
      </div>
    </form>
  );
}
