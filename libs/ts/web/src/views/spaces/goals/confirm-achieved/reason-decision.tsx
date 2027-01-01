"use client";

import { Button } from "@lorebay/ui/button";
import { ReasonField } from "@lorebay/ui/reason-field";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { Cancel, DecisionShell } from "../decision-shell/decision-shell";
import css from "../decision-shell/decision-shell.module.css";

export interface ReasonDecisionProps {
  title: string;
  context?: ReactNode;
  label: string;
  submit: string;
  hint?: string;
  initialReason?: string;
  optional?: boolean;
  disabled?: boolean;
  phone: boolean;
  focused?: boolean;
  onClose: () => void;
  onCancel?: () => void;
  onSend: (reason: string) => void;
  children?: ReactNode;
}

export function ReasonDecision({
  title,
  context,
  label,
  submit,
  hint,
  initialReason,
  optional,
  disabled,
  phone,
  focused,
  onClose,
  onCancel,
  onSend,
  children,
}: ReasonDecisionProps) {
  const id = useId();
  const form = useRef<HTMLFormElement>(null);
  const firstControl = () =>
    form.current?.querySelector<HTMLElement>("textarea, input") ?? null;
  useEffect(() => {
    if (focused) firstControl()?.focus({ preventScroll: true });
  }, [focused]);
  const cancel = onCancel ?? onClose;
  const [value, setValue] = useState({
    selectedId: null as string | null,
    text: initialReason ?? "",
  });
  const reason = value.text.trim();
  return (
    <DecisionShell
      title={title}
      context={context}
      phone={phone}
      focused={focused}
      onClose={cancel}
      initialFocus={firstControl}
      actions={
        <>
          <Button
            variant="primary"
            size={phone ? "touch" : "lg"}
            type="submit"
            form={id}
            disabled={disabled || (!optional && !reason)}
          >
            {submit}
          </Button>
          <Cancel phone={phone} onClick={cancel} />
        </>
      }
    >
      <form
        noValidate
        className={css.form}
        id={id}
        ref={form}
        onKeyDown={(event) => {
          if (event.defaultPrevented || event.nativeEvent.isComposing) return;
          if (
            event.key === "Enter" &&
            !event.shiftKey &&
            !event.altKey &&
            !event.ctrlKey &&
            !event.metaKey &&
            event.target instanceof HTMLTextAreaElement
          ) {
            event.preventDefault();
            event.currentTarget.requestSubmit();
            return;
          }
          if (event.key !== "Escape" || !focused) return;
          event.preventDefault();
          cancel();
        }}
        onSubmit={(event) => {
          event.preventDefault();
          if (!disabled && (optional || reason)) onSend(reason);
        }}
      >
        <ReasonField
          label={label}
          hint={hint}
          variant={optional ? "optional" : "required"}
          options={[]}
          size={phone ? "phone" : "default"}
          value={value}
          onValueChange={setValue}
        />
        {children}
      </form>
    </DecisionShell>
  );
}
