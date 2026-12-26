const languageNames: Readonly<Record<string, string>> = {
  en: "English",
  "zh-CN": "简体中文",
  qaa: "[qaa] English",
};

export function languageOptions(offered: readonly string[]) {
  return offered.map((tag) => ({ tag, name: languageNames[tag] ?? tag }));
}
