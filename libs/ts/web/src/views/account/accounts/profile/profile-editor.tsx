"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
  ComboboxTrigger,
  ComboboxValue,
} from "@lorebay/ui/combobox";
import { ConfirmDialog } from "@lorebay/ui/confirm-dialog";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { useFormats } from "@lorebay/ui/format";
import { Input } from "@lorebay/ui/input";
import type { Translate } from "@lorebay/ui/messages";
import { SlugInput, slugFromName, slugShape } from "@lorebay/ui/slug-field";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type SubmitEvent,
} from "react";
import { isReservedRoot } from "../../../../routes/reserved";
import type { ConfirmationPresence } from "../../../../shell/confirm-dialog-presence";
import { usernameWebBase } from "../sign-in/username-view";
import type { ProfileField, ProfileSave } from "./model";
import {
  buildTimeZoneOptions,
  sameTimeZone,
  timeZoneLabel,
} from "./time-zones";
import styles from "./profile-view.module.css";

const letters = new Intl.Segmenter();

type ValidationReason = "name" | "username" | "email" | "sameEmail";

function validate(
  field: ProfileField,
  value: string,
  invalidEmail: boolean,
): ValidationReason | undefined {
  if (
    field === "name" &&
    (!value || Array.from(letters.segment(value)).length > 100)
  )
    return "name";
  if (field === "username" && !slugShape.test(value)) return "username";
  if (field === "email" && (!value || invalidEmail)) return "email";
}

function validationText(t: Translate, reason: ValidationReason, value: string) {
  switch (reason) {
    case "name":
      return t("web.account.profile.editor.invalidName");
    case "username": {
      const rule = t("web.account.profile.editor.usernameRule");
      const folded = slugFromName(value);
      const suggested =
        folded && isReservedRoot(folded)
          ? `${folded.slice(0, 61).replace(/-+$/u, "")}-2`
          : folded;
      return suggested && suggested !== value
        ? t.rich("web.account.profile.usernameSuggestion", {
            rule,
            suggestion: () => <bdi>{suggested}</bdi>,
          })
        : rule;
    }
    case "email":
      return t("web.account.profile.editor.invalidEmail");
    case "sameEmail":
      return t("web.account.profile.editor.sameEmail");
  }
}

function profileFieldLabel(t: Translate, field: ProfileField) {
  switch (field) {
    case "name":
      return t("web.account.profile.fields.name");
    case "username":
      return t("web.account.profile.fields.username");
    case "email":
      return t("web.account.profile.fields.email");
    case "zone":
      return t("web.account.profile.fields.zone");
  }
}

function sheetTitle(
  t: Translate,
  field: Exclude<ProfileField, "zone">,
  compact?: boolean,
) {
  switch (field) {
    case "name":
      return t(
        compact
          ? "web.account.profile.editor.titleNamePhone"
          : "web.account.profile.editor.titleName",
      );
    case "username":
      return t(
        compact
          ? "web.account.profile.editor.titleUsernamePhone"
          : "web.account.profile.editor.titleUsername",
      );
    case "email":
      return t(
        compact
          ? "web.account.profile.editor.titleEmailPhone"
          : "web.account.profile.editor.titleEmail",
      );
  }
}

export function ProfileEditor({
  field,
  initialValue,
  value,
  timeZones,
  deviceZone,
  webBase,
  hasTokens,
  hasWebhooks,
  confirmBoth,
  compact,
  save,
  presence,
  finalFocus,
  onSave,
  onCancel,
}: {
  field: ProfileField;
  initialValue?: string;
  value: string;
  timeZones: readonly string[];
  deviceZone?: string;
  webBase: string;
  hasTokens: boolean;
  hasWebhooks: boolean;
  confirmBoth?: boolean;
  compact?: boolean;
  save?: ProfileSave;
  presence?: ConfirmationPresence;
  finalFocus?: () => HTMLElement | null;
  onSave: (value: string) => void;
  onCancel: () => void;
}) {
  const t = useTranslations();
  const format = useFormats();
  const id = useId();
  const control = useRef<HTMLInputElement | HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [draft, setDraft] = useState(
    initialValue ??
      (field === "email"
        ? ""
        : field === "zone"
          ? deviceZone && !sameTimeZone(deviceZone, value)
            ? deviceZone
            : value
          : value),
  );
  const [errorReason, setErrorReason] = useState<ValidationReason>();
  const [edited, setEdited] = useState(false);
  const [zoneOpen, setZoneOpen] = useState(false);
  const [zoneQuery, setZoneQuery] = useState("");
  const [zoneButton, setZoneButton] = useState<HTMLButtonElement | null>(null);
  const zoneOptions = useMemo(
    () =>
      field === "zone"
        ? buildTimeZoneOptions([value, deviceZone ?? "", ...timeZones], format)
        : [],
    [deviceZone, field, format, timeZones, value],
  );
  const saving = save?.state === "saving";
  const error = errorReason
    ? validationText(t, errorReason, draft.trim())
    : undefined;
  const message =
    error ?? (!edited && save?.state === "error" ? save.message : undefined);
  const label =
    field === "email"
      ? t("web.account.profile.editor.newEmail")
      : profileFieldLabel(t, field);
  const connections = format.list(
    [
      ...(hasTokens ? [t("web.account.profile.editor.tokens")] : []),
      ...(hasWebhooks ? [t("web.account.profile.editor.webhooks")] : []),
      t("web.account.profile.editor.agents"),
    ],
    "and",
  );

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
    "data-confirm-field": field === "zone" ? undefined : "",
  };

  useEffect(() => {
    if (field === "zone") control.current?.focus({ preventScroll: true });
  }, [field]);

  function change(next: string) {
    setDraft(next);
    setErrorReason(undefined);
    setEdited(true);
  }

  function submit() {
    if (saving) return;
    const next = draft.trim();
    const reason =
      validate(field, next, input.current?.validity.typeMismatch ?? false) ??
      (field === "email" && next.toLowerCase() === value.toLowerCase()
        ? "sameEmail"
        : undefined);
    if (reason) {
      setErrorReason(reason);
      control.current?.focus();
      return;
    }
    setEdited(false);
    onSave(next);
  }

  function handleFormSubmit(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    submit();
  }

  const confirmLabel =
    field === "email"
      ? t(
          confirmBoth === true
            ? "web.account.profile.editor.sendLinks"
            : confirmBoth === false
              ? "web.account.profile.editor.sendLink"
              : "web.account.profile.editor.sendConfirmation",
        )
      : t("web.account.profile.editor.save");

  if (field !== "zone") {
    const description =
      field === "email"
        ? t(
            confirmBoth === true
              ? "web.account.profile.editor.emailDescriptionBoth"
              : confirmBoth === false
                ? "web.account.profile.editor.emailDescriptionOne"
                : "web.account.profile.editor.emailDescriptionNeutral",
          )
        : field === "username"
          ? t("web.account.profile.editor.usernameDescription", {
              connections,
            })
          : undefined;
    const startValue = field === "email" ? "" : value;
    return (
      <ConfirmDialog
        open={presence?.open ?? true}
        onOpenChangeComplete={presence?.onOpenChangeComplete}
        role="dialog"
        presentation={compact ? "sheet" : "dialog"}
        title={sheetTitle(t, field, compact)}
        description={description}
        cancelLabel={t("web.account.profile.editor.cancel")}
        confirmLabel={confirmLabel}
        confirmLoading={saving}
        confirmLoadingLabel={t("web.account.profile.editor.saving")}
        dismissible={!saving}
        keepOnOutsidePress={draft !== startValue}
        finalFocus={finalFocus}
        onOpenChange={(open, details) => {
          if (open || saving) return;
          if (details.returnValue !== "confirm") {
            onCancel();
            return;
          }
          details.cancel();
          submit();
        }}
      >
        <form
          className={styles.sheetForm}
          noValidate
          onSubmit={handleFormSubmit}
        >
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
                  {t.rich("web.account.profile.editor.trySuggestion", {
                    value: () => <bdi>{save.suggestion}</bdi>,
                  })}
                </Button>
              )}
          </Field>
        </form>
      </ConfirmDialog>
    );
  }

  return (
    <form
      className={styles.editor}
      noValidate
      onSubmit={handleFormSubmit}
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
      <div className={styles.zoneField}>
        <VisuallyHidden id={id}>{label}</VisuallyHidden>
        <Combobox
          value={draft}
          open={zoneOpen}
          onOpenChange={(open) => {
            setZoneOpen(open);
            if (!open) setZoneQuery("");
          }}
          query={zoneQuery}
          onQueryChange={(next, details) => {
            if (details.reason === "input-change") setZoneQuery(next);
          }}
          itemToLabel={timeZoneLabel}
          presentation={compact ? "sheet" : "auto"}
          disabled={saving}
          onValueChange={(next) => {
            if (typeof next === "string") change(next);
          }}
        >
          <ComboboxTrigger
            ref={(node) => {
              control.current = node;
              setZoneButton(node);
            }}
            className={[styles.control, styles.zoneTrigger]
              .filter(Boolean)
              .join(" ")}
            aria-labelledby={`${id} ${id}-value`}
            aria-describedby={message ? `${id}-error` : undefined}
            aria-invalid={!!message || undefined}
          >
            <span id={`${id}-value`} className={styles.zoneValue}>
              <ComboboxValue />
            </span>
          </ComboboxTrigger>
          <ComboboxContent anchor={zoneButton} aria-label={label}>
            <ComboboxInput
              autoFocus
              aria-label={t("web.account.profile.editor.findZone")}
              placeholder={t("web.account.profile.editor.searchZone")}
            />
            <ComboboxList aria-label={label}>
              {zoneOptions.map((option) => (
                <ComboboxItem
                  key={option.value}
                  value={option.value}
                  label={option.label}
                  keywords={option.keywords}
                  trailing={
                    option.offset ? (
                      <span className={styles.zoneOffset}>{option.offset}</span>
                    ) : undefined
                  }
                />
              ))}
            </ComboboxList>
            <ComboboxEmpty>
              {t.rich("web.account.profile.editor.noZoneMatch", {
                query: () => <bdi>{zoneQuery.trim()}</bdi>,
              })}
            </ComboboxEmpty>
          </ComboboxContent>
        </Combobox>
        {message && (
          <p id={`${id}-error`} className={styles.fieldError} role="alert">
            {message}
          </p>
        )}
      </div>
      <div className={styles.actions}>
        <Button
          size="lg"
          variant="primary"
          type="submit"
          loading={saving}
          loadingLabel={t("web.account.profile.editor.saving")}
        >
          {confirmLabel}
        </Button>
        <Button
          size="lg"
          variant={compact ? "secondary" : "ghost"}
          type="button"
          disabled={saving}
          onClick={onCancel}
        >
          {t("web.account.profile.editor.cancel")}
        </Button>
      </div>
    </form>
  );
}
