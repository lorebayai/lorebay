"use client";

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
import {
  Field,
  FieldDescription,
  FieldError,
  FieldLabel,
} from "@lorebay/ui/field";
import { browserTimeZone, isTimeZone } from "@lorebay/ui/format";
import { Input } from "@lorebay/ui/input";
import { SlugInput } from "@lorebay/ui/slug-field";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type SubmitEvent,
} from "react";
import { usernameWebBase } from "../sign-in/username-view";
import { usernameRule } from "../sign-up/account-validation";
import { profileFields, type ProfileField, type ProfileSave } from "./model";
import { buildTimeZoneOptions, matchesTimeZoneQuery } from "./time-zones";
import styles from "./profile-view.module.css";

const letters = new Intl.Segmenter();

function emptySubscribe() {
  return () => {};
}

function getDeviceZone() {
  const zone = browserTimeZone();
  return isTimeZone(zone) ? zone : "";
}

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
  if (field === "zone" && !value) return "Choose a time zone.";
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
  const deviceZone = useSyncExternalStore(
    emptySubscribe,
    getDeviceZone,
    () => "",
  );
  const [draft, setDraft] = useState(
    initialValue ??
      (field === "email" ? "" : field === "zone" ? value || deviceZone : value),
  );
  const [error, setError] = useState<string>();
  const [edited, setEdited] = useState(false);
  const [zoneOpen, setZoneOpen] = useState(false);
  const [zoneQuery, setZoneQuery] = useState("");
  const [zoneButton, setZoneButton] = useState<HTMLButtonElement | null>(null);
  const zoneOptions = useMemo(
    () =>
      field === "zone"
        ? buildTimeZoneOptions([draft, deviceZone, ...timeZones])
        : [],
    [deviceZone, draft, field, timeZones],
  );
  const zoneMap = useMemo(
    () => new Map(zoneOptions.map((option) => [option.value, option])),
    [zoneOptions],
  );
  const saving = save?.state === "saving";
  const message =
    error ?? (!edited && save?.state === "error" ? save.message : undefined);
  const label = field === "email" ? "New email" : profileFields[field];
  const connections = new Intl.ListFormat("en").format([
    ...(hasTokens ? ["tokens"] : []),
    ...(hasWebhooks ? ["webhooks"] : []),
    "agents",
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
            filter={(item, query) => {
              const option = zoneMap.get(item.value);
              return option ? matchesTimeZoneQuery(option, query) : false;
            }}
            itemToLabel={(zone) => zoneMap.get(zone)?.label ?? zone}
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
                aria-label="Find a time zone"
                placeholder="Search by city or region…"
              />
              <ComboboxList aria-label={label}>
                {zoneOptions.map((option) => (
                  <ComboboxItem
                    key={option.value}
                    value={option.value}
                    label={option.label}
                    trailing={
                      option.offset ? (
                        <span className={styles.zoneOffset}>
                          {option.offset}
                        </span>
                      ) : undefined
                    }
                  />
                ))}
              </ComboboxList>
              <ComboboxEmpty>
                {zoneQuery.trim()
                  ? `No time zone matches “${zoneQuery.trim()}”.`
                  : "No time zones available."}
              </ComboboxEmpty>
            </ComboboxContent>
          </Combobox>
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
              Old links keep working, and nobody else can take the old username.
              Your {connections} keep working.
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
