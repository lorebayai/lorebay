"use client";

import { useTranslations } from "#translator";
import { ChevronDown } from "lucide-react";
import { Icon } from "../../../icon";
import { useId, type ReactNode } from "react";
import { Button } from "../../../primitives/button";
import { Field, FieldLabel } from "../../../primitives/field";
import {
  Menu,
  MenuContent,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "../../../primitives/menu";
import {
  TokenInput,
  TokenInputEditor,
  TokenInputToken,
  TokenInputTokenRemove,
  type TokenInputValue,
} from "../../../primitives/token-input";
import { RoleDetails } from "./role-picker";
import { roleLabel, type MemberRoleOption } from "./roles";
import styles from "./role-picker.module.css";

export type InvitePeopleFormProps = {
  organization: string;
  heading?: ReactNode;
  /** Uses a surrounding dialog or sheet title in place of the form's heading. */
  headingId?: string;
  roles: readonly MemberRoleOption[];
  variant?: "desktop" | "phone";
  mode?: "add" | "invite";
  startingSpace?: string;
  footerNotice?: ReactNode;
  emails: string;
  onEmailsChange: (emails: string) => void;
  role: string;
  onRoleChange: (role: string) => void;
  sending?: boolean;
  submitBlockedReason?: string;
  onSend: (people: { emails: string[]; role: string }) => void;
  onCancel: () => void;
};

const separators = /[\s,;]+/u;
const isEmail = (entry: string) => /^[^@\s]+@[^@\s]+\.[^@\s]+$/u.test(entry);

function entryText(parts: TokenInputValue) {
  return parts
    .map((part) => (typeof part === "string" ? part : `${part.value} `))
    .join("");
}

export function InvitePeopleForm({
  organization,
  heading,
  headingId,
  roles,
  variant = "desktop",
  mode = "add",
  startingSpace,
  footerNotice,
  emails,
  onEmailsChange,
  role,
  onRoleChange,
  sending = false,
  submitBlockedReason,
  onSend,
  onCancel,
}: InvitePeopleFormProps) {
  const t = useTranslations();
  const id = useId();
  const committed = emails.split(separators);
  const draft = committed.pop() ?? "";
  const entries = [...committed, draft].filter(Boolean);
  const tokens: TokenInputValue = committed
    .filter(Boolean)
    .map((value) => ({ type: "email", value, label: value }));
  if (draft) tokens.push(draft);
  const valid = entries.filter(isEmail);
  const addresses =
    mode === "invite"
      ? [...new Set(valid.map((address) => address.toLowerCase()))]
      : valid;
  const invalid = entries.filter((entry) => !isEmail(entry));
  const count = addresses.length;
  const availableRole = roles.some(({ id }) => id === role);
  const blockedReason =
    invalid.length === 1
      ? t("ui.people.invitePeopleForm.invalidEmail")
      : invalid.length > 1
        ? t("ui.people.invitePeopleForm.invalidEmails", {
            count: invalid.length,
          })
        : !count
          ? t("ui.people.invitePeopleForm.addEmail")
          : !availableRole
            ? t("ui.people.invitePeopleForm.chooseRole")
            : (submitBlockedReason ?? null);

  const cancel = (
    <Button
      type="button"
      size={variant === "phone" ? "touch" : "md"}
      onClick={onCancel}
    >
      {t("ui.people.invitePeopleForm.cancel")}
    </Button>
  );
  const send = (
    <Button
      type="submit"
      variant="primary"
      size={variant === "phone" ? "touch" : "md"}
      disabled={blockedReason !== null}
      focusableWhenDisabled
      loading={sending}
      aria-label={
        sending
          ? t(
              mode === "invite"
                ? "ui.people.invitePeopleForm.sending"
                : "ui.people.invitePeopleForm.adding",
            )
          : undefined
      }
      aria-describedby={blockedReason ? `${id}-why` : undefined}
    >
      {count
        ? t(
            mode === "invite"
              ? "ui.people.invitePeopleForm.sendCount"
              : "ui.people.invitePeopleForm.addCount",
            { count },
          )
        : t(
            mode === "invite"
              ? "ui.people.invitePeopleForm.send"
              : "ui.people.invitePeopleForm.addPeople",
          )}
    </Button>
  );

  return (
    <form
      noValidate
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
                {mode === "invite"
                  ? t("ui.people.invitePeopleForm.invitePeople")
                  : t.rich("ui.people.invitePeopleForm.addTo", {
                      organization,
                      name: (chunks) => <bdi>{chunks}</bdi>,
                    })}
              </h2>
            )}
          </div>
        )}
        <Field>
          <FieldLabel id={`${id}-emails`}>
            {t("ui.people.invitePeopleForm.emails")}
          </FieldLabel>
          <TokenInput
            value={tokens}
            variant={variant === "phone" ? "phone" : "default"}
            tokenDeletion="whole"
            submitShortcut="enter"
            onValueChange={(parts) => {
              onEmailsChange(entryText(parts));
            }}
            onSubmit={(parts) => {
              onEmailsChange(`${entryText(parts).trimEnd()} `);
            }}
            copy="label"
            getTokenDescription={({ value }) =>
              t(
                isEmail(value)
                  ? "ui.people.invitePeopleForm.emailToken"
                  : "ui.people.invitePeopleForm.invalidEmailToken",
              )
            }
            renderToken={(token) => (
              <TokenInputToken
                className={
                  isEmail(token.value) ? undefined : styles.invalidAddress
                }
              >
                <bdi>{token.label}</bdi>
                <TokenInputTokenRemove />
              </TokenInputToken>
            )}
          >
            <TokenInputEditor
              inputMode="email"
              spellCheck={false}
              aria-labelledby={`${id}-emails`}
              aria-invalid={invalid.length > 0 || undefined}
              aria-describedby={blockedReason ? `${id}-why` : undefined}
              onBlur={() => {
                if (draft) onEmailsChange(`${emails} `);
              }}
            />
          </TokenInput>
        </Field>
        <div>
          <Menu presentation={variant === "phone" ? "sheet" : "popover"}>
            <MenuTrigger
              render={<button type="button" className={styles.inviteRole} />}
            >
              <span className={styles.inviteLabel}>
                {t("ui.people.invitePeopleForm.role")}
              </span>{" "}
              <span className={styles.inviteValue}>
                {roleLabel(roles, role)}
              </span>
              <Icon icon={ChevronDown} />
            </MenuTrigger>
            <MenuContent
              aria-label={t("ui.people.invitePeopleForm.role")}
              align="end"
            >
              <MenuRadioGroup
                value={role}
                onValueChange={(id) => {
                  if (id) onRoleChange(id);
                }}
              >
                {roles.map((option) => (
                  <MenuRadioItem
                    key={option.id}
                    value={option.id}
                    label={option.label}
                  >
                    <RoleDetails option={option} />
                    <MenuItemIndicator />
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
            </MenuContent>
          </Menu>
          {startingSpace && (
            <div className={styles.inviteFact}>
              <span className={styles.inviteLabel}>
                {t("ui.people.invitePeopleForm.startsIn")}
              </span>{" "}
              <bdi className={styles.inviteValue}>{startingSpace}</bdi>
            </div>
          )}
        </div>
      </div>
      <div className={styles.inviteActions}>
        {footerNotice != null && (
          <div className={styles.inviteNotice}>{footerNotice}</div>
        )}
        {blockedReason && (
          <span className={styles.inviteWhy} id={`${id}-why`}>
            {blockedReason}
          </span>
        )}
        {variant === "phone" ? (
          <>
            {send}
            {cancel}
          </>
        ) : (
          <>
            {cancel}
            {send}
          </>
        )}
      </div>
    </form>
  );
}
