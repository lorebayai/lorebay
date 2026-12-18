"use client";

import { Button } from "@lorebay/ui/button";
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { SlugInput } from "@lorebay/ui/slug-field";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { useEffect, useId, useRef, useState, type SubmitEvent } from "react";
import { usernameWebBase } from "../sign-in/username-view";
import { usernameRule } from "../sign-up/account-validation";
import { profileFields, type ProfileField, type ProfileSave } from "./model";
import styles from "./profile-view.module.css";

const letters = new Intl.Segmenter();

function validate(field: ProfileField, value: string, invalidEmail: boolean) {
  if (
    field === "name" &&
    (!value || Array.from(letters.segment(value)).length > 100)
  )
    return "Enter a name of 1 to 100 characters.";
  if (field === "username" && !/^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/u.test(value))
    return usernameRule;
  if (field === "email" && (!value || invalidEmail))
    return "Enter a valid email address.";
}

export function ProfileEditor({
  field,
  initialValue,
  value,
  timeZones,
  webBase,
  hasTokens,
  hasWebhooks,
  confirmBoth,
  compact,
  save,
  onSave,
  onCancel,
}: {
  field: ProfileField;
  initialValue?: string;
  value: string;
  timeZones: readonly string[];
  webBase: string;
  hasTokens: boolean;
  hasWebhooks: boolean;
  confirmBoth?: boolean;
  compact?: boolean;
  save?: ProfileSave;
  onSave: (value: string) => void;
  onCancel: () => void;
}) {
  const id = useId();
  const control = useRef<HTMLInputElement | HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [draft, setDraft] = useState(
    initialValue ?? (field === "email" ? "" : value),
  );
  const [error, setError] = useState<string>();
  const [edited, setEdited] = useState(false);
  const [zoneOpen, setZoneOpen] = useState(false);
  const saving = save?.state === "saving";
  const message =
    error ?? (!edited && save?.state === "error" ? save.message : undefined);
  const label = field === "email" ? "New email" : profileFields[field];
  const connections = new Intl.ListFormat("en").format([
    ...(hasTokens ? ["tokens"] : []),
    ...(hasWebhooks ? ["webhooks"] : []),
    "agents at the new address",
  ]);

  const inputProps = {
    ref: (node: HTMLInputElement | null) => {
      input.current = node;
      control.current = node;
    },
    className: styles.control,
    name: field,
    value: draft,
    required: true,
    readOnly: saving,
    onValueChange: change,
    autoComplete: field,
  };

  useEffect(() => {
    control.current?.focus({ preventScroll: true });
  }, []);

  function change(value: string) {
    setDraft(value);
    setError(undefined);
    setEdited(true);
  }

  function submit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    if (saving) return;
    const next = draft.trim();
    const error =
      validate(field, next, input.current?.validity.typeMismatch ?? false) ??
      (field === "email" && next.toLowerCase() === value.toLowerCase()
        ? "Enter a different email address."
        : undefined);
    if (error) {
      setError(error);
      control.current?.focus();
      return;
    }
    setEdited(false);
    onSave(next);
  }

  return (
    <form
      className={styles.editor}
      noValidate
      onSubmit={submit}
      onKeyDown={(event) => {
        if (
          event.key !== "Escape" ||
          saving ||
          zoneOpen ||
          event.defaultPrevented
        )
          return;
        event.preventDefault();
        event.stopPropagation();
        onCancel();
      }}
    >
      {field === "zone" ? (
        <div className={styles.zoneField}>
          <VisuallyHidden id={id}>{label}</VisuallyHidden>
          <Select
            value={draft}
            open={zoneOpen}
            onOpenChange={setZoneOpen}
            disabled={saving}
            onValueChange={(next) => {
              if (typeof next === "string") change(next);
            }}
          >
            <SelectTrigger
              ref={(node) => {
                control.current = node;
              }}
              className={styles.control}
              aria-labelledby={id}
              aria-describedby={message ? `${id}-error` : undefined}
              aria-invalid={!!message || undefined}
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectList>
                {[...new Set([draft, ...timeZones])].map((zone) => (
                  <SelectItem value={zone} key={zone}>
                    {zone}
                  </SelectItem>
                ))}
              </SelectList>
            </SelectContent>
          </Select>
          {message && (
            <p id={`${id}-error`} className={styles.fieldError} role="alert">
              {message}
            </p>
          )}
        </div>
      ) : (
        <Field invalid={!!message}>
          <FieldLabel>{label}</FieldLabel>
          {field === "username" ? (
            <SlugInput
              {...inputProps}
              prefix={`${usernameWebBase(webBase)}/`}
            />
          ) : (
            <Input
              {...inputProps}
              type={field === "email" ? "email" : "text"}
              dir={field === "name" ? "auto" : undefined}
              autoCapitalize={field === "name" ? "words" : "off"}
              spellCheck={field === "name"}
            />
          )}
          {field === "username" && (
            <FieldDescription>
              Old links stop working once it changes, and someone else can take
              the old username only once the change finishes. Your {connections}{" "}
              keep working.
            </FieldDescription>
          )}
          {field === "email" && (
            <FieldDescription>
              {confirmBoth
                ? "A link goes to both addresses. Your email changes after both are confirmed."
                : "A link goes to the new address to confirm."}
            </FieldDescription>
          )}
          {message && <FieldError>{message}</FieldError>}
          {field === "username" &&
            !edited &&
            save?.state === "error" &&
            save.suggestion && (
              <Button
                size="page-action"
                variant="ghost"
                type="button"
                disabled={saving}
                onClick={() => {
                  change(save.suggestion ?? "");
                  control.current?.focus();
                }}
              >
                Try {save.suggestion}
              </Button>
            )}
        </Field>
      )}
      <div className={styles.actions}>
        <Button
          size="lg"
          variant="primary"
          type="submit"
          loading={saving}
          loadingLabel="Saving…"
        >
          {field === "email"
            ? confirmBoth
              ? "Send confirmation links"
              : "Send confirmation link"
            : "Save"}
        </Button>
        <Button
          size="lg"
          variant={compact ? "secondary" : "ghost"}
          type="button"
          disabled={saving}
          onClick={onCancel}
        >
          Cancel
        </Button>
      </div>
    </form>
  );
}
