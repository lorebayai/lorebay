"use client";

import { useLocale, useTranslations } from "#translator";
import {
  useActionState,
  useEffect,
  useLayoutEffect,
  useRef,
  useTransition,
  type ReactNode,
} from "react";

import { refusalText } from "../../shell/action-result";
import { useAppRefresh } from "../../shell/navigation";
import {
  LanguageForm,
  type LanguageOption,
} from "../../views/account/accounts/appearance/language-form";
import { LanguageMenu } from "../../views/account/accounts/appearance/language-menu";
import { LanguageSlotContext } from "../../views/account/accounts/language-slot";
import { signedOutLanguageAction } from "../actions/sign-in-language";
import { stripCodeFromAddress } from "./use-auth-submission";

export function LanguageSwitch({
  show = true,
  options,
  selected,
  holdsCode = false,
  header = false,
  variant = "form",
  children,
}: {
  show?: boolean;
  options: readonly LanguageOption[];
  selected: string;
  holdsCode?: boolean;
  header?: boolean;
  variant?: "form" | "menu";
  children?: ReactNode;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const refresh = useAppRefresh();
  const [transitionPending, startTransition] = useTransition();
  const [state, action, actionPending] = useActionState(
    signedOutLanguageAction,
    null,
  );
  const pending = actionPending || transitionPending;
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
  const refusalMessage =
    !pending && refusal
      ? (refusalText(t, { messageKey: refusal.messageKey }) ??
        t("web.account.appearance.languageRefused"))
      : undefined;
  const picker = show ? (
    variant === "menu" ? (
      <LanguageMenu
        options={options}
        selected={refusal?.submitted ?? selected}
        pending={pending}
        offline={false}
        refusal={refusalMessage}
        onSelect={(next) => {
          const form = new FormData();
          form.set("language", next);
          startTransition(() => {
            action(form);
          });
        }}
      />
    ) : (
      <LanguageForm
        header={header}
        options={options}
        selected={refusal?.submitted ?? selected}
        action={action}
        pending={pending}
        offline={false}
        refusal={refusalMessage}
      />
    )
  ) : null;

  if (header) return picker;

  return (
    <LanguageSlotContext.Provider value={picker}>
      {children}
    </LanguageSlotContext.Provider>
  );
}
