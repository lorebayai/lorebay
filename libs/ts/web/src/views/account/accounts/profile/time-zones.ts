import { isTimeZone } from "@lorebay/ui/format";

const zoneAliases: Readonly<Record<string, string>> = {
  "Asia/Calcutta": "Asia/Kolkata",
  "Asia/Katmandu": "Asia/Kathmandu",
  "Asia/Rangoon": "Asia/Yangon",
  "Asia/Saigon": "Asia/Ho_Chi_Minh",
  "America/Buenos_Aires": "America/Argentina/Buenos_Aires",
  "America/Cordoba": "America/Argentina/Cordoba",
  "America/Jujuy": "America/Argentina/Jujuy",
  "America/Mendoza": "America/Argentina/Mendoza",
  "America/Catamarca": "America/Argentina/Catamarca",
  "America/Indianapolis": "America/Indiana/Indianapolis",
  "America/Louisville": "America/Kentucky/Louisville",
  "America/Godthab": "America/Nuuk",
  "Europe/Kiev": "Europe/Kyiv",
  "Europe/Uzhgorod": "Europe/Kyiv",
  "Europe/Zaporozhye": "Europe/Kyiv",
  "Atlantic/Faeroe": "Atlantic/Faroe",
  "Africa/Asmera": "Africa/Asmara",
  "America/Coral_Harbour": "America/Atikokan",
  "Pacific/Enderbury": "Pacific/Kanton",
  "Pacific/Ponape": "Pacific/Pohnpei",
  "Pacific/Truk": "Pacific/Chuuk",
};

const aliasTerms = new Map<string, string[]>();
for (const [legacy, current] of Object.entries(zoneAliases)) {
  const existing = aliasTerms.get(current) ?? [];
  const legacyCity = (legacy.split("/").at(-1) ?? legacy).replaceAll("_", " ");
  const currentCity = (current.split("/").at(-1) ?? current).replaceAll(
    "_",
    " ",
  );
  existing.push(legacy, legacyCity, current, currentCity);
  aliasTerms.set(current, existing);
}

/** Maps renamed IANA time zone IDs to one canonical ID for comparison and deduplication. */
export function canonicalTimeZone(zone: string): string {
  const trimmed = zone.trim();
  return zoneAliases[trimmed] ?? trimmed;
}

export function sameTimeZone(
  a: string | undefined | null,
  b: string | undefined | null,
): boolean {
  if (!a || !b) return false;
  return canonicalTimeZone(a) === canonicalTimeZone(b);
}

function zoneParts(zone: string): { city: string; region: string } {
  const segments = zone.split("/");
  return {
    city: (segments.at(-1) ?? zone).replaceAll("_", " "),
    region: segments.slice(0, -1).join(" – ").replaceAll("_", " "),
  };
}

/** Formats an IANA time zone ID for display, leading with the city name. */
export function timeZoneLabel(zone: string): string {
  const trimmed = zone.trim();
  if (!trimmed) return "";
  const { city, region } = zoneParts(trimmed);
  return region ? `${city}, ${region}` : city;
}

export interface TimeZoneOption {
  readonly value: string;
  readonly city: string;
  readonly region: string;
  readonly offset: string;
  readonly label: string;
  readonly keywords: string[];
}

function offsetText(
  zone: string,
  now: Date,
): { offset: string; short: string } {
  try {
    const raw =
      new Intl.DateTimeFormat("en-US", {
        timeZone: zone,
        timeZoneName: "shortOffset",
      })
        .formatToParts(now)
        .find((part) => part.type === "timeZoneName")?.value ?? "";
    const offset =
      raw === "GMT" ? "UTC+0" : raw.replace(/^GMT/u, "UTC").replace("-", "−");
    const short =
      new Intl.DateTimeFormat("en-US", {
        timeZone: zone,
        timeZoneName: "short",
      })
        .formatToParts(now)
        .find((part) => part.type === "timeZoneName")?.value ?? "";
    return { offset, short };
  } catch {
    return { offset: "", short: "" };
  }
}

export function buildTimeZoneOptions(
  zones: readonly string[],
): readonly TimeZoneOption[] {
  const now = new Date();
  const seen = new Set<string>();
  const options: TimeZoneOption[] = [];
  for (const raw of zones) {
    const zone = raw.trim();
    if (!zone) continue;
    const canonical = canonicalTimeZone(zone);
    if (seen.has(canonical)) continue;
    seen.add(canonical);
    const { city, region } = zoneParts(zone);
    const { offset, short } = isTimeZone(zone)
      ? offsetText(zone, now)
      : { offset: "", short: "" };
    const label = region ? `${city}, ${region}` : city;
    const asciiOffset = offset.replace("−", "-");
    const aliases = aliasTerms.get(canonical) ?? [];
    const keywords = [
      region,
      zone,
      zone.replaceAll("/", " ").replaceAll("_", " "),
      ...(offset
        ? [offset, asciiOffset, asciiOffset.replace(/^UTC/u, "")]
        : []),
      ...(short ? [short] : []),
      ...aliases,
    ].filter(Boolean);
    options.push({ value: zone, city, region, offset, label, keywords });
  }
  return options.sort(
    (a, b) => a.city.localeCompare(b.city) || a.region.localeCompare(b.region),
  );
}
