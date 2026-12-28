"use client";

import { useLocale, useTranslations } from "#translator";
import {
  useActionState,
  useEffect,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from "react";

import { refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import {
  LanguageForm,
  type LanguageOption,
} from "../../views/account/accounts/appearance/language-form";
import { LanguageSlotContext } from "../../views/account/accounts/language-slot";
import { signedOutLanguageAction } from "../actions/sign-in-language";
import { stripCodeFromAddress } from "./use-auth-submission";

export function LanguageSwitch({
  show = true,
  options,
  selected,
  holdsCode = false,
  header = false,
  children,
}: {
  show?: boolean;
  options: readonly LanguageOption[];
  selected: string;
  holdsCode?: boolean;
  header?: boolean;
  children?: ReactNode;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const refresh = useAppRefresh();
  const [state, action, pending] = useActionState(
    signedOutLanguageAction,
    null,
  );
  const refreshed = useRef(state);

  useEffect(() => {
    if (state?.ok && refreshed.current !== state) {
      refreshed.current = state;
      refresh();
    }
  }, [state, refresh]);

  useLayoutEffect(() => {
    // A refresh can reapply the original route URL before its secrets are stripped again.
    if (holdsCode && !pending) stripCodeFromAddress();
  }, [holdsCode, locale, pending, state]);

  const refusal = state && !state.ok ? state : undefined;
  const picker = show ? (
    <LanguageForm
      header={header}
      options={options}
      selected={refusal?.submitted ?? selected}
      action={action}
      pending={pending}
      offline={false}
      refusal={
        !pending && refusal
          ? (refusalText(t, { messageKey: refusal.messageKey }) ??
            t("web.account.appearance.languageRefused"))
          : undefined
      }
    />
  ) : null;

  if (header) return picker;

  return (
    <LanguageSlotContext.Provider value={picker}>
      {children}
    </LanguageSlotContext.Provider>
  );
}
