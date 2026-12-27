import "server-only";

import { cookies, headers } from "next/headers";

import { configuredLocales } from "./configured-locales";
import { acceptedLanguages, languageCookie, matchedLocale } from "./locale";

export type SignInLanguages = {
  language?: string;
  languageDetected?: string;
};

/** Resolves a cookie tag to its canonical offered tag without matching other regions. */
export function canonicalOfferedTag(
  raw: string | undefined,
  offered: readonly string[] = configuredLocales(),
): string | undefined {
  if (!raw) return undefined;
  const lower = raw.toLowerCase();
  return offered.find((tag) => tag.toLowerCase() === lower);
}

/** Reads the signed-out choice and the browser's match independently, omitting absent values. */
export async function signInLanguages(
  cookieValue?: string,
  acceptLanguage?: string | null,
): Promise<SignInLanguages | undefined> {
  const offered = configuredLocales();
  const rawCookie = cookieValue ?? (await cookies()).get(languageCookie)?.value;
  const rawHeader =
    acceptLanguage !== undefined
      ? acceptLanguage
      : (await headers()).get("accept-language");
  const language = canonicalOfferedTag(rawCookie, offered);
  const languageDetected = matchedLocale(acceptedLanguages(rawHeader), offered);
  if (!language && !languageDetected) return undefined;
  return {
    ...(language !== undefined && { language }),
    ...(languageDetected !== undefined && { languageDetected }),
  };
}
