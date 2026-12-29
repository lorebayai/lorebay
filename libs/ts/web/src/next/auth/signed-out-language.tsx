import "server-only";

import { cookies } from "next/headers";
import type { ReactNode } from "react";

import { languageOptions } from "../../language-options";
import { configuredLocales } from "../../server/configured-locales";
import { languageCookie } from "../../server/locale";
import { canonicalOfferedTag } from "../../server/sign-in-languages";
import { Messages } from "../messages";
import { LanguageSwitch } from "./language-switch";

async function selectedLanguage(offered: readonly string[]) {
  const raw = (await cookies()).get(languageCookie)?.value;
  return canonicalOfferedTag(raw, offered) ?? "";
}

/** Reads the offered languages and the saved choice, with an empty choice for Automatic. */
export async function readSignedOutLanguage() {
  const offered = configuredLocales();
  return {
    options: languageOptions(offered),
    selected: await selectedLanguage(offered),
  };
}

/** Renders the signed-out language form as an action for a page header. */
export function SignedOutLanguagePicker({
  options,
  selected,
}: Awaited<ReturnType<typeof readSignedOutLanguage>>) {
  return (
    <Messages areas={["web.account"]}>
      <LanguageSwitch header options={options} selected={selected} />
    </Messages>
  );
}

export async function SignedOutLanguage({
  show,
  holdsCode = false,
  variant = "form",
  children,
}: {
  show: boolean;
  holdsCode?: boolean;
  variant?: "form" | "menu";
  children: ReactNode;
}) {
  const offered = configuredLocales();
  if (offered.length < 2) return children;
  if (!show)
    return (
      <LanguageSwitch
        show={false}
        options={[]}
        selected=""
        holdsCode={holdsCode}
        variant={variant}
      >
        {children}
      </LanguageSwitch>
    );
  return (
    <LanguageSwitch
      show
      options={languageOptions(offered)}
      selected={await selectedLanguage(offered)}
      holdsCode={holdsCode}
      variant={variant}
    >
      {children}
    </LanguageSwitch>
  );
}
