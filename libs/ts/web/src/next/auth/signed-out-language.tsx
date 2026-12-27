import "server-only";

import { cookies } from "next/headers";
import type { ReactNode } from "react";

import { languageOptions } from "../../language-options";
import { configuredLocales } from "../../server/configured-locales";
import { languageCookie } from "../../server/locale";
import { canonicalOfferedTag } from "../../server/sign-in-languages";
import { LanguageSwitch } from "./language-switch";

export async function SignedOutLanguage({
  show,
  holdsCode = false,
  children,
}: {
  show: boolean;
  holdsCode?: boolean;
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
      >
        {children}
      </LanguageSwitch>
    );
  const raw = (await cookies()).get(languageCookie)?.value;
  const selected = canonicalOfferedTag(raw, offered) ?? "";
  return (
    <LanguageSwitch
      show
      options={languageOptions(offered)}
      selected={selected}
      holdsCode={holdsCode}
    >
      {children}
    </LanguageSwitch>
  );
}
