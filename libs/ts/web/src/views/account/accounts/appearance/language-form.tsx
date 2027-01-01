"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Notice } from "@lorebay/ui/notice";
import { NativeSelect } from "@lorebay/ui/select";
import { useId, type ReactNode } from "react";

import styles from "./appearance-view.module.css";

export type LanguageOption = { tag: string; name: string };

export function LanguageForm({
  options,
  selected,
  action,
  pending,
  offline,
  refusal,
  header = false,
  autoSubmit = false,
  children,
}: {
  options: readonly LanguageOption[];
  selected: string;
  action?: (form: FormData) => void;
  pending?: boolean;
  offline?: boolean;
  refusal?: string;
  header?: boolean;
  autoSubmit?: boolean;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const id = useId();
  if (header && options.length < 2) return null;
  const applyOnChange = header || autoSubmit;

  const label = t("web.account.appearance.language");
  const saveButton = (
    <Button
      type="submit"
      size="page-action"
      loading={pending}
      disabled={offline}
      focusableWhenDisabled
    >
      {t("web.account.appearance.saveLanguage")}
    </Button>
  );
  return (
    <form action={action} noValidate className={styles.language}>
      {!header && (
        <h2>
          <label htmlFor={id}>{label}</label>
        </h2>
      )}
      {children}
      <div className={styles.languageControls}>
        <NativeSelect
          id={id}
          aria-label={header ? label : undefined}
          key={selected}
          name="language"
          disabled={offline || (applyOnChange && pending)}
          defaultValue={
            options.some(({ tag }) => tag === selected) ? selected : ""
          }
          onChange={
            applyOnChange
              ? (event) => {
                  if (offline || pending) return;
                  event.currentTarget.form?.requestSubmit();
                }
              : undefined
          }
        >
          <option value="">
            {t("web.account.appearance.automaticLanguage")}
          </option>
          {options.map(({ tag, name }) => (
            <option key={tag} value={tag} lang={tag}>
              {name}
            </option>
          ))}
        </NativeSelect>
        {applyOnChange && !refusal ? (
          <noscript>{saveButton}</noscript>
        ) : (
          saveButton
        )}
      </div>
      {refusal && (
        <Notice tone="warning" role="status">
          {refusal}
        </Notice>
      )}
    </form>
  );
}
