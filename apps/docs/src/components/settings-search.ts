import data from "../../../../docs/reference/server-owners/settings.json";

export interface Setting {
  key: string;
  section: string;
  group: string;
  env: string | null;
  label: string;
  meaning: string;
  default: string;
  range: string;
  defaultDisplay?: string;
  example?: string;
  popular?: number;
}

export const settings: readonly Setting[] = data.settings;

export const popularSettings = settings
  .filter((setting) => setting.popular !== undefined)
  .toSorted((a, b) => (a.popular ?? 0) - (b.popular ?? 0));

export const settingGroups = data.groups.map((group) => ({
  ...group,
  count: settings.filter((setting) => setting.group === group.id).length,
}));

export function settingId(setting: Setting): string {
  return `${setting.section}/${setting.key}`;
}

export function plainMeaning(setting: Setting): string {
  return setting.meaning
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replaceAll("`", "");
}

const DURATION_UNITS = new Map([
  ["ms", "millisecond"],
  ["s", "second"],
  ["m", "minute"],
  ["h", "hour"],
  ["d", "day"],
]);

export function readableValue(value: string, locale: string): string {
  const [, amount, suffix = ""] = /^(\d+)([a-z]+)$/.exec(value) ?? [];
  const unit = DURATION_UNITS.get(suffix);
  if (unit) {
    return new Intl.NumberFormat(locale, {
      style: "unit",
      unit,
      unitDisplay: "long",
    }).format(Number(amount));
  }
  const size = /^(\d+)((?:[KMG]i?)?B)$/.exec(value);
  if (size) {
    const [, count, bytes = ""] = size;
    return `${new Intl.NumberFormat(locale).format(Number(count))} ${bytes}`;
  }
  return /^\d{4,}$/.test(value)
    ? new Intl.NumberFormat(locale).format(Number(value))
    : value;
}

/** Turns a table cell's code spans into words, such as `400d` into "400 days". */
export function readableCell(cell: string, locale: string): string {
  return cell.replace(/`([^`]*)`/g, (_, value: string) =>
    readableValue(value, locale),
  );
}

function searchedTexts(setting: Setting): string[] {
  return [
    setting.label,
    `${setting.key} ${setting.env ?? ""}`,
    plainMeaning(setting),
  ].map((text) => text.toLowerCase());
}

function containsAll(text: string, terms: readonly string[]): boolean {
  return terms.every((term) => text.includes(term));
}

// Whole-phrase matches come first, each ordered by label, then key, then meaning.
function rank(
  setting: Setting,
  phrase: string,
  words: readonly string[],
): number {
  const texts = searchedTexts(setting);
  const whole = texts.findIndex((text) => text.includes(phrase));
  if (whole !== -1) return whole;
  const apart = texts.findIndex((text) => containsAll(text, words));
  return texts.length + (apart === -1 ? texts.length : apart);
}

/** Matches settings that have every word of the query. */
export function searchSettings(query: string): {
  results: Setting[];
  terms: string[];
} {
  const phrase = query.trim().toLowerCase();
  if (!phrase) return { results: [], terms: [] };
  const words = phrase.split(/\s+/);
  const results = settings
    .filter((setting) => containsAll(searchedTexts(setting).join("\n"), words))
    .toSorted(
      (a, b) =>
        rank(a, phrase, words) - rank(b, phrase, words) ||
        (a.popular ?? Infinity) - (b.popular ?? Infinity),
    );
  return { results, terms: [phrase, ...words] };
}
