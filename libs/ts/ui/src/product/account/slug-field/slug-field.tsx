"use client";

import { useTranslations } from "#translator";
import { CircleCheck, CircleX, Info } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { slugFromName } from "../../../format/search-text";
import { Icon } from "../../../icon";
import type { Translate } from "../../../../messages";
import { Button } from "../../../primitives/button";
import { Input } from "../../../primitives/input";
import { LtrValue } from "../../../primitives/ltr-value";
import { Spinner } from "../../../primitives/spinner";
import { cx } from "../../../styles/cx";
import styles from "./slug-field.module.css";

type SlugConflict =
  | { status: "taken"; suggestions: readonly string[] }
  | { status: "reserved"; suggestions?: readonly string[] };

export type SlugAvailability = { status: "free" } | SlugConflict;

export type SlugSaveResult = { status: "saved" } | SlugConflict;

type SlugFieldParts = {
  inputId: string;
  field: ReactNode;
  status: ReactNode;
  availableSlug?: string;
  save: ReactNode;
};

export interface SlugFieldProps {
  /** The saved slug at mount. Key the field by record when switching profiles. */
  defaultValue: string;
  /** An optional unsaved draft to restore at mount. */
  defaultDraft?: string;
  onDraftChange?: (slug: string) => void;
  variant?: "inline" | "split";
  label: string;
  /** The server address before the slug, including its trailing slash. */
  prefix: string;
  /** Plain name of the organization or owner; omit for the reader's own address. */
  addressOwner?: string;
  hint: string;
  checkAvailability: (
    slug: string,
    options: { signal: AbortSignal },
  ) => SlugAvailability | Promise<SlugAvailability>;
  /** Report saved or a conflict, or reject to let the reader retry. */
  onSave: (
    slug: string,
    options: { signal: AbortSignal },
  ) => SlugSaveResult | Promise<SlugSaveResult>;
  className?: string;
  /** Places feedback in the status part when the caller lays out the field and status separately. */
  statusOutsideField?: boolean;
  renderLayout?: (parts: SlugFieldParts) => ReactNode;
}

const checkDelay = 300;
const isolate = (value: string) => `\u2068${value}\u2069`;
export const slugShape = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;

type SlugInvalidReason = "empty" | "tooLong" | "invalidShape";

function validationReason(slug: string): SlugInvalidReason | undefined {
  if (!slug) return "empty";
  if (slug.length > 63) return "tooLong";
  if (!slugShape.test(slug)) return "invalidShape";
}

type Draft = { slug: string; verified?: true };

type CheckResult =
  | SlugAvailability
  | { status: "invalid"; reason: SlugInvalidReason; suggestion?: string }
  | { status: "checking" | "check-error" | "save-error" | "saved" };

function feedback(
  t: Translate,
  result: CheckResult,
  slug: string,
  prefix: string,
  addressOwner: string | undefined,
  compact: boolean,
) {
  const address = () => (
    <LtrValue className={compact ? undefined : styles.mono}>
      {prefix}
      {slug}
    </LtrValue>
  );
  const slugValue = () => <LtrValue className={styles.mono}>{slug}</LtrValue>;
  switch (result.status) {
    case "checking":
      return { text: t("ui.account.slugField.checking") };
    case "free":
      return {
        icon: CircleCheck,
        text: t.rich("ui.account.slugField.free", { address }),
      };
    case "saved":
      return {
        icon: CircleCheck,
        text: addressOwner
          ? t.rich("ui.account.slugField.savedOwner", {
              name: () => <bdi>{addressOwner}</bdi>,
              address,
            })
          : t.rich("ui.account.slugField.saved", { address }),
      };
    case "taken":
      return {
        icon: CircleX,
        text: t.rich("ui.account.slugField.taken", { address }),
      };
    case "reserved":
      return {
        icon: CircleX,
        text: t.rich("ui.account.slugField.reserved", {
          slug: slugValue,
          brand: t("brand"),
        }),
      };
    case "invalid":
      return {
        icon: Info,
        text: t(
          result.reason === "empty"
            ? "ui.account.slugField.empty"
            : result.reason === "tooLong"
              ? "ui.account.slugField.tooLong"
              : "ui.account.slugField.invalidShape",
        ),
      };
    case "check-error":
      return { icon: Info, text: t("ui.account.slugField.checkError") };
    case "save-error":
      return { icon: Info, text: t("ui.account.slugField.saveError") };
  }
}

export function SlugField({
  defaultValue,
  defaultDraft,
  onDraftChange,
  variant = "inline",
  label,
  prefix,
  addressOwner,
  hint,
  checkAvailability,
  onSave,
  className,
  statusOutsideField,
  renderLayout,
}: SlugFieldProps) {
  const t = useTranslations();
  const inputId = useId();
  const statusId = useId();
  const hintId = useId();
  const inputRef = useRef<HTMLInputElement>(null);
  const saveRef = useRef<HTMLButtonElement>(null);
  const [original, setOriginal] = useState(defaultValue);
  const [draft, setDraft] = useState<Draft>(() => ({
    slug: defaultDraft ?? defaultValue,
  }));
  const latestDraft = useRef(draft);
  const saveRequest = useRef<AbortController | null>(null);
  const [saving, setSaving] = useState(false);
  const [checked, setChecked] = useState<{
    draft: Draft;
    result: CheckResult;
  }>();
  const requestAvailability = useEffectEvent(checkAvailability);
  const slug = draft.slug;
  const changed = slug !== original;
  const current = checked?.draft === draft ? checked.result : undefined;
  const result = changed
    ? (current ?? (draft.verified ? ({ status: "free" } as const) : undefined))
    : current?.status === "saved"
      ? current
      : undefined;
  const status = result?.status;
  const showSave = changed || saving;
  const canSave = !saving && (status === "free" || status === "save-error");

  function changeDraft(slug: string, verified?: true) {
    if (slug !== latestDraft.current.slug) onDraftChange?.(slug);
    const next = { slug, verified };
    latestDraft.current = next;
    setDraft(next);
  }

  useEffect(() => {
    if (!changed || draft.verified) return;
    const request = new AbortController();
    const { signal } = request;
    const publish = (result: CheckResult) => {
      if (!signal.aborted && latestDraft.current === draft) {
        setChecked({ draft, result });
      }
    };
    async function probeFallback(
      base: string,
    ): Promise<readonly string[] | undefined> {
      const stem = base.slice(0, 61).replace(/-+$/g, "");
      const candidate = `${stem}-2`;
      try {
        const probed = await requestAvailability(candidate, { signal });
        if (probed.status === "free") return [candidate];
        if (probed.status === "taken" && probed.suggestions.length) {
          return probed.suggestions;
        }
      } catch {
        // The error stays actionable when probing a fallback fails.
      }
      return undefined;
    }
    async function check() {
      if (signal.aborted || latestDraft.current !== draft) return;
      publish({ status: "checking" });
      const invalid = validationReason(draft.slug);
      if (invalid) {
        const fixed = slugFromName(draft.slug) ?? "";
        let suggestion: string | undefined;
        if (!validationReason(fixed)) {
          try {
            const probed = await requestAvailability(fixed, { signal });
            if (probed.status === "free") {
              suggestion = fixed;
            } else if (probed.status === "taken") {
              suggestion = probed.suggestions[0];
            } else {
              suggestion =
                probed.suggestions?.[0] ?? (await probeFallback(fixed))?.[0];
            }
          } catch {
            // The original format error is actionable when suggestion checking fails.
          }
        }
        publish({ status: "invalid", reason: invalid, suggestion });
        return;
      }
      try {
        const next = await requestAvailability(draft.slug, { signal });
        if (next.status === "reserved" && !next.suggestions?.length) {
          const suggestions = await probeFallback(draft.slug);
          if (suggestions?.length) {
            publish({ status: "reserved", suggestions });
            return;
          }
        }
        publish(next);
      } catch {
        publish({ status: "check-error" });
      }
    }
    const timer = setTimeout(() => void check(), checkDelay);
    return () => {
      clearTimeout(timer);
      request.abort();
    };
  }, [draft, changed]);

  useEffect(() => () => saveRequest.current?.abort(), []);

  function save() {
    if (!canSave || saveRequest.current || latestDraft.current !== draft)
      return;
    const request = new AbortController();
    saveRequest.current = request;
    setSaving(true);
    void finishSave(request, draft);
  }

  async function finishSave(request: AbortController, submitted: Draft) {
    let saved = false;
    try {
      const result = await onSave(submitted.slug, { signal: request.signal });
      if (request.signal.aborted) return;
      if (result.status !== "saved") {
        if (latestDraft.current === submitted)
          setChecked({ draft: submitted, result });
        return;
      }
      saved = true;
      setOriginal(submitted.slug);
      if (latestDraft.current.slug === submitted.slug) {
        setChecked({ draft: latestDraft.current, result: { status: "saved" } });
      }
    } catch {
      if (!request.signal.aborted && latestDraft.current === submitted) {
        setChecked({ draft: submitted, result: { status: "save-error" } });
      }
    } finally {
      if (!request.signal.aborted) {
        const savedSlug = saved ? submitted.slug : original;
        if (
          latestDraft.current.slug === savedSlug &&
          saveRef.current === document.activeElement
        ) {
          restoreInputFocus();
        }
        saveRequest.current = null;
        setSaving(false);
      }
    }
  }

  function restoreInputFocus() {
    const input = inputRef.current;
    const target =
      statusOutsideField && !input?.checkVisibility()
        ? input?.closest("details")?.querySelector("summary")
        : input;
    target?.focus({ preventScroll: true });
  }
  const suggestions =
    result?.status === "taken" || result?.status === "reserved"
      ? [...new Set(result.suggestions ?? [])]
          .filter(
            (value) =>
              value !== slug && value !== original && !validationReason(value),
          )
          .slice(0, 3)
      : result?.status === "invalid" &&
          result.suggestion &&
          result.suggestion !== original
        ? [result.suggestion]
        : [];
  const message = result
    ? feedback(
        t,
        result,
        slug,
        prefix,
        addressOwner,
        Boolean(statusOutsideField),
      )
    : undefined;
  const shortStatus =
    statusOutsideField && (status === "free" || status === "taken");
  const fixedPrefix = (
    <span className={styles.prefix} dir="ltr" aria-hidden="true">
      {prefix}
    </span>
  );
  const statusLine = (
    <>
      <p
        className={styles.message}
        id={statusId}
        role="status"
        data-mark={shortStatus ? status : undefined}
      >
        {status === "checking" && statusOutsideField && <Spinner />}
        {shortStatus ? (
          <span className={styles.statusMark} aria-hidden="true" />
        ) : (
          message?.icon && (
            <Icon icon={message.icon} className={styles.messageIcon} />
          )
        )}
        {message && <span dir="auto">{message.text}</span>}
      </p>
      {suggestions.length > 0 && (
        <div className={styles.suggestions}>
          {suggestions.map((suggestion) => (
            <Button
              key={suggestion}
              className={styles.suggestion}
              size="sm"
              title={suggestion}
              onClick={() => {
                restoreInputFocus();
                changeDraft(suggestion, true);
              }}
            >
              {t.rich("ui.account.slugField.useSuggestion", {
                value: () => (
                  <span className={styles.mono} dir="ltr">
                    {suggestion}
                  </span>
                ),
              })}
            </Button>
          ))}
        </div>
      )}
      {status === "check-error" && (
        <div className={styles.suggestions}>
          <Button
            size="sm"
            onClick={() => {
              restoreInputFocus();
              changeDraft(slug);
            }}
          >
            {t("ui.account.slugField.tryAgain")}
          </Button>
        </div>
      )}
    </>
  );
  const field = (
    <div
      className={cx(styles.field, className)}
      data-variant={variant}
      data-state={status}
    >
      {variant === "split" && fixedPrefix}
      <label className={styles.box} dir="ltr">
        {variant === "inline" && fixedPrefix}
        <Input
          id={inputId}
          ref={inputRef}
          type="text"
          className={styles.input}
          value={slug}
          onValueChange={(value) => {
            changeDraft(value);
          }}
          spellCheck={false}
          autoComplete="off"
          autoCapitalize="none"
          aria-label={t("ui.account.slugField.inputLabel", {
            label: isolate(label),
            prefix: isolate(prefix),
          })}
          aria-describedby={`${statusId} ${hintId}`}
          aria-invalid={
            status === "taken" || status === "reserved" || status === "invalid"
          }
        />
        {status === "checking" && !statusOutsideField && (
          <Spinner className={styles.checkSpinner} />
        )}
      </label>
      {(!renderLayout || !statusOutsideField) && statusLine}
      <p className={styles.hint} id={hintId}>
        {hint}
      </p>
    </div>
  );
  const saveButton = showSave ? (
    <Button
      className={styles.save}
      data-layout={variant}
      variant="primary"
      size={variant === "split" ? "touch" : "md"}
      ref={saveRef}
      disabled={!canSave}
      focusableWhenDisabled
      aria-busy={saving || undefined}
      aria-describedby={statusId}
      onClick={save}
    >
      {saving ? (
        <span className={styles.saving}>
          <Spinner />
          {t("ui.account.slugField.saving")}
        </span>
      ) : (
        t("ui.account.slugField.save")
      )}
    </Button>
  ) : null;
  return renderLayout ? (
    renderLayout({
      inputId,
      field,
      status: statusOutsideField ? (
        <div
          className={styles.status}
          data-variant={variant}
          data-state={status}
        >
          {statusLine}
        </div>
      ) : null,
      availableSlug: status === "free" ? slug : undefined,
      save: saveButton,
    })
  ) : (
    <>
      {field}
      {saveButton}
    </>
  );
}
