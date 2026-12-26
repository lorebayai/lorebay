import coreLocales from "../../../../../locales.json";

/** The cookie holding the language a person picked before signing in. */
export const languageCookie = "__Host-lorebay-language";

/** The locales both Core and the Host list, plus the test-only fixture language when on. */
export function offeredLocales(
  hostLocales: readonly string[] = ["en"],
  fixture = false,
): string[] {
  const offered = coreLocales.filter((locale) => hostLocales.includes(locale));
  return fixture ? [...offered, "qaa"] : offered;
}

/** The tags among an `Accept-Language` header's first ten entries that accept, best first. */
export function acceptedLanguages(header: string | null): string[] {
  return (header ?? "")
    .split(",")
    .slice(0, 10)
    .map((entry) => {
      const [tag = "", ...parameters] = entry
        .split(";")
        .map((part) => part.trim());
      const q = parameters.find((part) => /^q\s*=/iu.test(part));
      return { tag, weight: q === undefined ? 1 : Number(q.split("=")[1]) };
    })
    .filter(
      ({ tag, weight }) =>
        tag !== "" && tag !== "*" && weight > 0 && weight <= 1,
    )
    .sort((a, b) => b.weight - a.weight)
    .map(({ tag }) => tag);
}

function parseTag(tag: string): Intl.Locale | undefined {
  try {
    return new Intl.Locale(tag);
  } catch (error) {
    if (!(error instanceof RangeError)) throw error;
    return undefined;
  }
}

/** Matches one wanted tag against `offered` using language and script, else `undefined`. */
export function matchSingleLocale(
  tag: string,
  offered: readonly string[],
): string | undefined {
  const locale = parseTag(tag);
  if (!locale) return undefined;
  const full = locale.maximize();
  const sameScript = ({ language, script }: Intl.Locale) =>
    language === full.language && script === full.script;
  return (
    offered.find((other) => other.toLowerCase() === tag.toLowerCase()) ??
    offered.find((other) => sameScript(new Intl.Locale(other).maximize()))
  );
}

/** The first wanted tag an offered locale of the same language and script serves, else `en`. */
export function matchLocale(
  wanted: readonly string[],
  offered: readonly string[],
): string {
  const earlier: Intl.Locale[] = [];
  for (const tag of wanted) {
    const locale = parseTag(tag);
    if (!locale) continue;
    const full = locale.maximize();
    const sameScript = ({ language, script }: Intl.Locale) =>
      language === full.language && script === full.script;
    // Browsers send `zh-TW,zh`, and a bare `zh` alone would mean Simplified Chinese.
    const contradicted =
      !locale.script &&
      !locale.region &&
      earlier.some(
        (other) => other.language === full.language && !sameScript(other),
      );
    earlier.push(full);
    if (contradicted) continue;
    const match = matchSingleLocale(tag, offered);
    if (match) return match;
  }
  return "en";
}
