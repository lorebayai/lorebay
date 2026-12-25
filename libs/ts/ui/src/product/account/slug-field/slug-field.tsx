"use client";

import { CircleCheck, CircleX, Info } from "lucide-react";
import {
  useEffect,
  useEffectEvent,
  useId,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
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
  save: ReactNode;
};

export interface SlugFieldProps {
  /** The saved slug at mount. Key the field by record when switching profiles. */
  defaultValue: string;
  /** An optional unsaved draft to restore at mount. */
  defaultDraft?: string;
  variant?: "inline" | "split";
  label: string;
  /** The server address before the slug, including its trailing slash. */
  prefix: string;
  addressOwner: string;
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
  renderLayout?: (parts: SlugFieldParts) => ReactNode;
}

const checkDelay = 300;
export const slugShape = /^[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?$/;

function validationMessage(slug: string) {
  if (!slug) return "Enter an address.";
  if (slug.length > 63) return "Use 63 characters or fewer.";
  if (!slugShape.test(slug))
    return "Use lowercase letters, digits and hyphens, starting and ending with a letter or digit.";
}

const plainLetters: Readonly<Record<string, string>> = {
  ß: "ss",
  æ: "ae",
  ð: "d",
  đ: "d",
  ħ: "h",
  ı: "i",
  ł: "l",
  ŋ: "n",
  ø: "o",
  œ: "oe",
  ŧ: "t",
  þ: "th",
};

/** Turns a name or draft into a slug using the server's Latin letter folding. */
export function slugFromName(value: string): string {
  let folded = "";
  for (const character of value
    .normalize("NFKD")
    .replace(/\p{Mark}+/gu, "")
    .toLowerCase()) {
    folded += plainLetters[character] ?? character;
  }
  return folded
    .replace(/[^a-z0-9]+/g, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 63)
    .replace(/-+$/g, "");
}

type Draft = { slug: string; verified?: true };

type CheckResult =
  | SlugAvailability
  | { status: "invalid"; message: string; suggestion?: string }
  | { status: "checking" | "check-error" | "save-error" | "saved" };

function feedback(
  result: CheckResult,
  slug: string,
  prefix: string,
  addressOwner: string,
  hasSuggestions: boolean,
) {
  const address = (
    <LtrValue className={styles.mono}>
      {prefix}
      {slug}
    </LtrValue>
  );
  const quoted = (
    <>
      &quot;<LtrValue className={styles.mono}>{slug}</LtrValue>&quot;
    </>
  );
  switch (result.status) {
    case "checking":
      return { text: "Checking" };
    case "free":
      return { icon: CircleCheck, text: <>{address} is free</> };
    case "saved":
      return {
        icon: CircleCheck,
        text: (
          <>
            Saved. {addressOwner} address is {address} now.
          </>
        ),
      };
    case "taken":
      return {
        icon: CircleX,
        text: (
          <>
            {quoted} is taken.{hasSuggestions && " These are free:"}
          </>
        ),
      };
    case "reserved":
      return {
        icon: CircleX,
        text: (
          <>
            {quoted} is reserved for Lorebay&apos;s own pages.
            {hasSuggestions && " Try:"}
          </>
        ),
      };
    case "invalid":
      return { icon: Info, text: result.message };
    case "check-error":
      return { icon: Info, text: "Couldn't check this address." };
    case "save-error":
      return { icon: Info, text: "Couldn't save this address. Try again." };
  }
}

export function SlugField({
  defaultValue,
  defaultDraft,
  variant = "inline",
  label,
  prefix,
  addressOwner,
  hint,
  checkAvailability,
  onSave,
  className,
  renderLayout,
}: SlugFieldProps) {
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
      const invalid = validationMessage(draft.slug);
      if (invalid) {
        const fixed = slugFromName(draft.slug);
        let suggestion: string | undefined;
        if (!validationMessage(fixed)) {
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
        publish({ status: "invalid", message: invalid, suggestion });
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

  const restoreInputFocus = () =>
    inputRef.current?.focus({ preventScroll: true });
  const suggestions =
    result?.status === "taken" || result?.status === "reserved"
      ? [...new Set(result.suggestions ?? [])]
          .filter(
            (value) =>
              value !== slug && value !== original && !validationMessage(value),
          )
          .slice(0, 3)
      : result?.status === "invalid" &&
          result.suggestion &&
          result.suggestion !== original
        ? [result.suggestion]
        : [];
  const message = result
    ? feedback(result, slug, prefix, addressOwner, suggestions.length > 0)
    : undefined;
  const fixedPrefix = (
    <span className={styles.prefix} dir="ltr" aria-hidden="true">
      {prefix}
    </span>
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
          aria-label={`${label}, after ${prefix}`}
          aria-describedby={`${statusId} ${hintId}`}
          aria-invalid={
            status === "taken" || status === "reserved" || status === "invalid"
          }
        />
        {status === "checking" && <Spinner className={styles.checkSpinner} />}
      </label>
      <p className={styles.message} id={statusId} role="status">
        {message?.icon && (
          <Icon icon={message.icon} className={styles.messageIcon} />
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
              {(status === "invalid" || status === "reserved") && "Use "}
              <span className={styles.mono} dir="ltr">
                {suggestion}
              </span>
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
            Try again
          </Button>
        </div>
      )}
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
          Saving
        </span>
      ) : (
        "Save"
      )}
    </Button>
  ) : null;
  return renderLayout ? (
    renderLayout({ inputId, field, save: saveButton })
  ) : (
    <>
      {field}
      {saveButton}
    </>
  );
}
