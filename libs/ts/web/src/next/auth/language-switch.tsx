"use client";

import { useLocale, useTranslations } from "#translator";
import {
  useActionState,
  useEffect,
  useLayoutEffect,
  useRef,
  useSyncExternalStore,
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

const noopSubscribe = () => () => {};
const subscribeOnline = (onChange: () => void) => {
  window.addEventListener("online", onChange);
  window.addEventListener("offline", onChange);
  return () => {
    window.removeEventListener("online", onChange);
    window.removeEventListener("offline", onChange);
  };
};
const isOnline = () => navigator.onLine;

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
  const hydrated = useSyncExternalStore(
    noopSubscribe,
    () => true,
    () => false,
  );
  const online = useSyncExternalStore(subscribeOnline, isOnline, () => true);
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
    hydrated ? (
      <LanguageMenu
        options={options}
        selected={refusal?.submitted ?? selected}
        pending={pending}
        offline={!online}
        refusal={refusalMessage}
        side={header ? "bottom" : "top"}
        align={header ? "end" : "center"}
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
        offline={!online}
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
