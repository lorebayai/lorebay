"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { ReasonField } from "@lorebay/ui/reason-field";
import { useEffect, useRef, useState } from "react";
import css from "../decision-shell/decision-shell.module.css";

export function WaitingReason({
  phone,
  submit,
  onSend,
  onCancel,
}: {
  phone: boolean;
  submit: string;
  onSend: (reason: string) => void;
  onCancel: () => void;
}) {
  const t = useTranslations();
  const [value, setValue] = useState({
    selectedId: null as string | null,
    text: "",
  });
  const form = useRef<HTMLFormElement>(null);
  useEffect(() => {
    form.current?.querySelector("textarea")?.focus({ preventScroll: true });
  }, []);
  const reason = value.text.trim();
  const size = phone ? "touch" : "lg";
  return (
    <form
      noValidate
      className={css.form}
      ref={form}
      onSubmit={(event) => {
        event.preventDefault();
        if (reason) onSend(reason);
      }}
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
        if (event.key !== "Escape") return;
        event.stopPropagation();
        event.preventDefault();
        onCancel();
      }}
    >
      <ReasonField
        size={phone ? "phone" : "default"}
        label={t("web.goalPages.waitingReason.reason")}
        variant="required"
        value={value}
        onValueChange={setValue}
        options={[]}
      />
      <div className={css.inlineActions} data-phone={phone || undefined}>
        <Button variant="primary" size={size} type="submit" disabled={!reason}>
          {submit}
        </Button>
        <Button variant="ghost" size={size} type="button" onClick={onCancel}>
          {t("web.goalPages.waitingReason.cancel")}
        </Button>
      </div>
    </form>
  );
}
