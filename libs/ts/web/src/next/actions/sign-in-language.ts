"use server";

import { host } from "@host";
import { cookies, headers } from "next/headers";
import { redirect } from "next/navigation";

import type { WebMessageKey } from "../../../messages";
import { requestAddress, returnAddress } from "../../server/address";
import { getConfig } from "../../server/config";
import { configuredLocales } from "../../server/configured-locales";
import { languageCookie } from "../../server/locale";
import { cookieChange } from "../../server/session-cookie";
import { canonicalOfferedTag } from "../../server/sign-in-languages";

export type SignedOutLanguageResult =
  | { ok: true; submitted: string }
  | {
      ok: false;
      code: "validation.failed";
      submitted: string;
      messageKey: WebMessageKey;
    };

export async function signedOutLanguageAction(
  _previous: SignedOutLanguageResult | null,
  form: FormData,
): Promise<SignedOutLanguageResult> {
  const raw = form.get("language");
  const value = typeof raw === "string" ? raw : undefined;
  const offered = configuredLocales();
  if (offered.length < 2) {
    return {
      ok: false,
      code: "validation.failed",
      submitted: "",
      messageKey: "web.account.appearance.languageInvalid",
    };
  }
  const canonical = value === "" ? "" : canonicalOfferedTag(value, offered);
  if (canonical === undefined) {
    return {
      ok: false,
      code: "validation.failed",
      submitted: "",
      messageKey: "web.account.appearance.languageInvalid",
    };
  }
  const store = await cookies();
  const lifetime = getConfig().languageCookie.lifetimeSeconds;
  store.set(
    canonical === ""
      ? cookieChange(languageCookie, "", 0)
      : cookieChange(languageCookie, canonical, lifetime),
  );
  const request = await headers();
  if (!request.has("next-action")) {
    redirect(returnAddress(host.bases, await requestAddress()).href);
  }
  return { ok: true, submitted: canonical };
}
