"use client";

import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import { isOtherTaskKey } from "../../tasks/task-page/task-verdict-reason";
import { Button, type ButtonProps } from "@lorebay/ui/button";
import { DialogFooter } from "@lorebay/ui/dialog";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "@lorebay/ui/disclosure";
import { Field, FieldError, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import { OutcomeLine, type WriteOutcome } from "@lorebay/ui/outcome-line";
import {
  ReasonField,
  resolveReasonField,
  type ReasonFieldOption,
  type ReasonFieldValue,
} from "@lorebay/ui/reason-field";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectTrigger,
  SelectValue,
} from "@lorebay/ui/select";
import { Textarea } from "@lorebay/ui/textarea";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  useEffect,
  useId,
  useRef,
  useState,
  type ComponentType,
  type ReactNode,
} from "react";
import { ActionRow, type SplitDecisionLayout } from "./action-row";
import css from "./decision-view.module.css";

const REASON_LIMIT = 2_000;

export type DecisionReason = {
  cancelLabel?: string;
  label: string;
  variant: "optional" | "required";
  options: readonly ReasonFieldOption[];
  choiceRequired?: boolean;
  placeholder?: string;
  duplicatePlaceholder?: string;
  duplicateKind?: "task";
  hint?: string;
  tagDisclosure?: string;
  submit: string;
  // Request changes requires written words even when the reader chooses a tag.
  written?: boolean;
};

export type FocusedReason = {
  backFirst?: boolean;
  disabled?: boolean;
  currentTaskKey?: string;
  focusOnOpen?: boolean;
  hideLabel?: boolean;
};

export type ReasonDraft = {
  value: ReasonFieldValue;
  focus: boolean;
  onValueChange: (value: ReasonFieldValue) => void;
};

export const emptyReason: ReasonFieldValue = { selectedId: null, text: "" };

export function declineKnowledge(t: Translate): readonly ReasonFieldOption[] {
  return [
    { id: "duplicate", label: t("web.requests.decline.duplicateOf") },
    {
      id: "untrue",
      label: t("web.requests.decline.notTrue"),
      value: "Not true",
    },
    {
      id: "place",
      label: t("web.requests.decline.wrongPlace"),
      value: "Wrong place",
    },
    {
      id: "unneeded",
      label: t("web.requests.decline.notNeeded"),
      value: "Not needed",
    },
  ];
}
export function declineResult(t: Translate): readonly ReasonFieldOption[] {
  return [
    { id: "duplicate", label: t("web.requests.decline.duplicateOf") },
    {
      id: "unneeded",
      label: t("web.requests.decline.notNeeded"),
      value: "Not needed",
    },
    {
      id: "approach",
      label: t("web.requests.decline.wrongApproach"),
      value: "Wrong approach",
    },
  ];
}
export function changeTags(t: Translate): readonly ReasonFieldOption[] {
  return [
    { id: "incomplete", label: t("web.requests.changeTag.incomplete") },
    { id: "evidence", label: t("web.requests.changeTag.needsEvidence") },
    { id: "errors", label: t("web.requests.changeTag.hasErrors") },
  ];
}

function FocusedReasonFields({
  form,
  phone,
  disabled,
  value,
  setValue,
  duplicate,
  invalidDuplicate,
  duplicateError,
  choiceLabel,
  countId,
  hideLabel,
}: {
  form: DecisionReason;
  phone: boolean;
  disabled?: boolean;
  value: ReasonFieldValue;
  setValue: (value: ReasonFieldValue) => boolean;
  duplicate: boolean;
  invalidDuplicate: boolean;
  duplicateError?: string;
  choiceLabel?: string;
  countId: string;
  hideLabel?: boolean;
}) {
  const t = useTranslations();
  const hintId = useId();
  const optionalChoice = form.written || form.variant === "optional";
  const choice =
    choiceLabel ??
    t(
      form.written
        ? "web.requests.reasonForm.tag"
        : "web.requests.reasonForm.reason",
    );
  const label =
    form.variant === "optional"
      ? t("web.requests.reasonForm.optionalLabel", { label: form.label })
      : form.label;
  const field = (
    <Field className={css.focusedField}>
      {hideLabel ? (
        <VisuallyHidden>
          <FieldLabel>{label}</FieldLabel>
        </VisuallyHidden>
      ) : (
        <FieldLabel>{label}</FieldLabel>
      )}
      <Textarea
        aria-describedby={form.hint ? `${hintId} ${countId}` : countId}
        rows={3}
        required={form.variant === "required"}
        disabled={disabled}
        placeholder={form.placeholder}
        value={value.text}
        onValueChange={(text, details) => {
          if (!setValue({ ...value, text })) details.cancel();
        }}
      />
    </Field>
  );
  const options = (
    <div className={css.focusedField}>
      <Select
        value={value.selectedId ?? "none"}
        presentation={phone ? "sheet" : "popover"}
        disabled={disabled}
        onValueChange={(id) => {
          if (typeof id !== "string") return;
          setValue({
            selectedId: id === "none" ? null : id,
            text:
              id === "duplicate" || value.selectedId === "duplicate"
                ? ""
                : value.text,
          });
        }}
      >
        <SelectLabel>
          {optionalChoice
            ? t("web.requests.reasonForm.optionalLabel", { label: choice })
            : choice}
        </SelectLabel>
        <SelectTrigger className={css.fullChoice}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent sheetTitle={choice}>
          <SelectList>
            <SelectItem value="none">
              {t(
                form.written
                  ? "web.requests.reasonForm.noTag"
                  : optionalChoice
                    ? "web.requests.reasonForm.noReason"
                    : "web.requests.reasonForm.chooseReason",
              )}
            </SelectItem>
            {form.options.map(({ id, label }) => (
              <SelectItem key={id} value={id}>
                {id === "duplicate"
                  ? t(
                      form.duplicateKind === "task"
                        ? "web.requests.reasonForm.duplicateOfTaskOption"
                        : "web.requests.reasonForm.duplicateOfEntryOption",
                    )
                  : label}
              </SelectItem>
            ))}
          </SelectList>
        </SelectContent>
      </Select>
    </div>
  );
  return (
    <>
      {form.hint && (
        <p className={css.taskChangeHint} id={hintId}>
          {form.hint}
        </p>
      )}
      {(form.written || form.options.length === 0) && field}
      {form.options.length > 0 &&
        (form.tagDisclosure ? (
          <Disclosure
            className={css.tagDisclosure}
            defaultOpen={value.selectedId !== null}
          >
            <DisclosureTrigger
              variant="line"
              className={css.tagDisclosureTrigger}
            >
              {form.tagDisclosure}
            </DisclosureTrigger>
            <DisclosurePanel>{options}</DisclosurePanel>
          </Disclosure>
        ) : (
          options
        ))}
      {duplicate ? (
        <Field
          className={css.focusedField}
          invalid={invalidDuplicate || Boolean(duplicateError)}
        >
          <FieldLabel>
            {t(
              form.duplicateKind === "task"
                ? "web.requests.reasonForm.duplicateTaskKeyLabel"
                : "web.requests.reasonForm.entryNameOrKeyLabel",
            )}
          </FieldLabel>
          <Input
            dir={form.duplicateKind === "task" ? "ltr" : "auto"}
            aria-describedby={countId}
            required
            disabled={disabled}
            placeholder={
              form.duplicateKind === "task"
                ? t("web.requests.reasonForm.duplicateTaskPlaceholder")
                : undefined
            }
            value={value.text}
            onChange={(event) => {
              setValue({ ...value, text: event.target.value });
            }}
          />
          {(invalidDuplicate || duplicateError) && (
            <FieldError>
              {invalidDuplicate
                ? t("web.requests.reasonForm.invalidTaskKey")
                : duplicateError}
            </FieldError>
          )}
        </Field>
      ) : (
        !form.written &&
        form.variant === "optional" &&
        form.options.length > 0 &&
        field
      )}
    </>
  );
}

export function ReasonForm({
  form,
  size,
  phone,
  disabled,
  readOnly = false,
  send,
  cancel,
  stacked,
  actionSize,
  actionDensity,
  stickyFooter,
  compact,
  submitVariant,
  actionClassName,
  confirmation,
  dialog,
  dialogShell,
  footer: Footer,
  overlay,
  focused,
  compactTaskKey,
  currentTaskKey,
  draft,
  error,
  onClearError,
  outcome,
  children,
}: {
  form: DecisionReason;
  size?: "compact";
  phone: boolean;
  disabled?: boolean;
  readOnly?: boolean;
  send: (reason: string, value: ReasonFieldValue) => void;
  cancel: () => void;
  stacked?: boolean;
  actionSize?: ButtonProps["size"];
  actionDensity?: ButtonProps["density"];
  stickyFooter?: boolean;
  compact?: boolean;
  submitVariant?: "primary" | "secondary";
  actionClassName?: string;
  confirmation?: { blockedLabel: string; tone?: "danger" };
  dialog?: boolean;
  dialogShell?: boolean;
  /** Draws the actions in place of the form's own row, still inside the form. */
  footer?: ComponentType<{ children: ReactNode }>;
  overlay?: boolean;
  focused?: FocusedReason;
  compactTaskKey?: string;
  currentTaskKey?: string;
  /** Holds the reason above the form, so it outlives a remount; the form takes focus only when `focus` is set. */
  draft?: ReasonDraft;
  error?: string;
  onClearError?: () => void;
  outcome?: WriteOutcome;
  /** Splits the form fields into the body container while keeping actions in the footer. */
  children?: SplitDecisionLayout;
}) {
  const t = useTranslations();
  const formId = useId();
  const countId = useId();
  const [tooLong, setTooLong] = useState(false);
  const [ownValue, setOwnValue] = useState<ReasonFieldValue>(emptyReason);
  const [invalidSubmit, setInvalidSubmit] = useState(false);
  const value = draft?.value ?? ownValue;
  const setValue = draft?.onValueChange ?? setOwnValue;
  const updateValue = (next: ReasonFieldValue) => {
    const overLimit = Array.from(next.text).length > REASON_LIMIT;
    setTooLong(overLimit);
    if (overLimit) return false;
    if (error) onClearError?.();
    if (invalidSubmit) setInvalidSubmit(false);
    setValue(next);
    return true;
  };
  const body = useRef<HTMLFormElement>(null);
  const taskChangeHintId = useId();
  const compactChanges = Boolean(compactTaskKey && form.written);
  const formDisabled = Boolean(disabled || focused?.disabled);
  const duplicate = value.selectedId === "duplicate";
  const count = Array.from(value.text).length;
  const showCount = !duplicate && count >= REASON_LIMIT * 0.8;
  const text = value.text.trim();
  const { filled, value: resolved } = resolveReasonField(value, form.options);
  const label = form.options.find(({ id }) => id === value.selectedId)?.label;
  const duplicateText =
    form.duplicateKind === "task" ? text.toUpperCase() : text;
  const validDuplicate =
    !duplicate ||
    form.duplicateKind !== "task" ||
    isOtherTaskKey(
      text,
      currentTaskKey ?? focused?.currentTaskKey ?? compactTaskKey,
    );
  const inputsValid =
    validDuplicate &&
    (form.choiceRequired
      ? label !== undefined && (!duplicate || !!text)
      : form.variant === "optional"
        ? !duplicate || !!text
        : form.written || duplicate || form.options.length === 0
          ? !!text
          : filled);
  const ready =
    !formDisabled && !readOnly && inputsValid && count <= REASON_LIMIT;
  const focusOnOpen = draft?.focus ?? focused?.focusOnOpen ?? true;
  useEffect(() => {
    if (!focusOnOpen) return;
    body.current
      ?.querySelector<HTMLElement>("button, textarea")
      ?.focus({ preventScroll: true });
    body.current?.scrollIntoView({ block: "nearest" });
  }, [focusOnOpen]);
  const buttonSize = actionSize ?? (stacked ? (phone ? "touch" : "lg") : "md");
  const usesFocusedFields = Boolean(
    focused || compactTaskKey || form.choiceRequired || form.tagDisclosure,
  );
  const showsInlineDuplicate = usesFocusedFields && duplicate;
  const submitLabel =
    !inputsValid && confirmation
      ? duplicate && form.duplicateKind === "task"
        ? t("web.requests.reasonForm.enterTaskKey")
        : confirmation.blockedLabel
      : form.submit;
  const invalidMessage =
    invalidSubmit && !formDisabled && !inputsValid
      ? duplicate
        ? form.duplicateKind === "task" && text
          ? t("web.requests.reasonForm.invalidTaskKey")
          : t("web.requests.reasonForm.duplicateRequired")
        : t("web.requests.reasonForm.requiredInput")
      : undefined;
  const submit = (
    <Button
      className={actionClassName}
      variant={confirmation?.tone ?? submitVariant ?? "primary"}
      size={buttonSize}
      density={actionDensity}
      type="submit"
      form={children ? formId : undefined}
      disabled={!ready}
    >
      {submitLabel}
    </Button>
  );
  const safe = (
    <Button
      type="button"
      className={actionClassName}
      size={buttonSize}
      density={actionDensity}
      variant={confirmation ? "secondary" : "ghost"}
      disabled={formDisabled}
      onClick={cancel}
    >
      {form.cancelLabel ??
        t(
          focused
            ? "web.requests.reasonForm.back"
            : "web.requests.reasonForm.cancel",
        )}
    </Button>
  );
  const actions = Footer ? (
    <Footer>
      {focused?.backFirst ? safe : submit}
      {focused?.backFirst ? submit : safe}
    </Footer>
  ) : dialog && dialogShell ? (
    <>
      {submit}
      {safe}
    </>
  ) : confirmation || dialog || overlay ? (
    <DialogFooter
      className={
        confirmation
          ? css.confirmationActions
          : overlay
            ? css.overlayActions
            : css.dialogActions
      }
      data-phone={phone || undefined}
    >
      {submit}
      {safe}
    </DialogFooter>
  ) : (
    <ActionRow compact={compact} sticky={stickyFooter}>
      {submit}
      {safe}
    </ActionRow>
  );
  const fields = (
    <form
      id={children ? formId : undefined}
      ref={body}
      noValidate
      data-decision-reason=""
      data-focused={focused ? "" : undefined}
      data-phone={phone || undefined}
      data-task-change={compactChanges || undefined}
      className={css.editor}
      data-size={size}
      onSubmit={(event) => {
        event.preventDefault();
        if (!ready) {
          if (!formDisabled && !readOnly) setInvalidSubmit(true);
          return;
        }
        const words = duplicate
          ? t("web.requests.reasonForm.duplicateOfTarget", {
              target: duplicateText,
            })
          : text;
        send(
          form.written
            ? [label, words].filter(Boolean).join(" · ")
            : duplicate
              ? words
              : [label, text].filter(Boolean).join(" · ") || resolved,
          {
            selectedId: value.selectedId,
            text: duplicate ? duplicateText : text,
          },
        );
      }}
      onKeyDown={(event) => {
        if (event.defaultPrevented || event.nativeEvent.isComposing) return;
        if (
          event.key === "Enter" &&
          !event.shiftKey &&
          event.target instanceof HTMLTextAreaElement
        ) {
          event.preventDefault();
          event.currentTarget.requestSubmit();
          return;
        }
        if (event.key !== "Escape") return;
        event.preventDefault();
        event.stopPropagation();
        cancel();
      }}
    >
      {(error ?? invalidMessage) && !showsInlineDuplicate && (
        <OutcomeLine
          outcome={{ kind: "refused", message: error ?? invalidMessage ?? "" }}
        />
      )}
      {readOnly ? (
        <Field>
          <FieldLabel>{form.label}</FieldLabel>
          <Textarea dir="auto" rows={3} value={value.text} readOnly />
        </Field>
      ) : compactChanges ? (
        <>
          <div
            className={css.taskChangeTags}
            role="group"
            aria-label={t("web.requests.reasonForm.whatShouldChange")}
          >
            {form.options.map(({ id, label }) => {
              const pressed = value.selectedId === id;
              return (
                <Button
                  key={id}
                  type="button"
                  size={phone ? "touch" : "md"}
                  aria-pressed={pressed}
                  disabled={formDisabled}
                  onClick={() => {
                    updateValue({ ...value, selectedId: pressed ? null : id });
                  }}
                >
                  <span className={css.taskChangeTag}>{label}</span>
                </Button>
              );
            })}
          </div>
          <Field className={css.focusedField}>
            <FieldLabel>{form.label}</FieldLabel>
            <Textarea
              aria-describedby={
                form.hint ? `${taskChangeHintId} ${countId}` : countId
              }
              rows={1}
              required
              disabled={formDisabled}
              value={value.text}
              onValueChange={(text, details) => {
                if (!updateValue({ ...value, text })) details.cancel();
              }}
            />
          </Field>
          {form.hint && (
            <p className={css.taskChangeHint} id={taskChangeHintId}>
              {form.hint}
            </p>
          )}
        </>
      ) : usesFocusedFields ? (
        <FocusedReasonFields
          form={form}
          phone={phone}
          disabled={formDisabled}
          value={value}
          setValue={updateValue}
          duplicate={duplicate}
          invalidDuplicate={duplicate && !!text && !validDuplicate}
          duplicateError={error ?? (duplicate ? invalidMessage : undefined)}
          choiceLabel={compactTaskKey && !form.written ? form.label : undefined}
          countId={countId}
          hideLabel={focused?.hideLabel}
        />
      ) : (
        <ReasonField
          label={form.label}
          size={phone ? "phone" : "default"}
          variant={form.variant}
          options={form.options}
          aria-describedby={countId}
          disabled={formDisabled}
          placeholder={
            duplicate
              ? (form.duplicatePlaceholder ??
                t("web.requests.reasonForm.duplicatePlaceholder"))
              : form.placeholder
          }
          hint={form.hint}
          value={value}
          onValueChange={(next, _resolution, cancel) => {
            if (!updateValue(next)) cancel?.();
          }}
        />
      )}
      {!readOnly && (
        <p
          className={css.evidence}
          id={countId}
          hidden={!showCount && !tooLong}
        >
          {showCount &&
            t("web.requests.reasonForm.characterCount", {
              count,
              limit: REASON_LIMIT,
            })}
          <span aria-live="polite">
            {tooLong && (
              <>
                {showCount && " "}
                {t("web.requests.reasonForm.editTooLong")}
              </>
            )}
          </span>
        </p>
      )}
      {outcome && <OutcomeLine outcome={outcome} />}
      {!children && actions}
    </form>
  );
  return children ? children({ fields, actions }) : fields;
}
