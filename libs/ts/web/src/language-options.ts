const languageNames: Readonly<Record<string, string>> = {
  en: "English",
  "zh-CN": "简体中文",
  qaa: "[qaa] English",
};

export type LanguageVendorCodes = {
  readonly turnstile: string;
  readonly hcaptcha: string;
  readonly identity: string;
};

/** Maps offered Lorebay tags to each provider's own language code; test tags stay unmapped. */
export const languageVendorCodes: Readonly<
  Record<string, LanguageVendorCodes>
> = {
  en: { turnstile: "en", hcaptcha: "en", identity: "en" },
  "zh-CN": { turnstile: "zh-cn", hcaptcha: "zh-CN", identity: "zh-CN" },
};

export function languageOptions(offered: readonly string[]) {
  return offered.map((tag) => ({ tag, name: languageNames[tag] ?? tag }));
}
