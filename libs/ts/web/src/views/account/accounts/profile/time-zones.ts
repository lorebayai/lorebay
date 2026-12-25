import { isTimeZone } from "@lorebay/ui/format";

export interface TimeZoneOption {
  readonly value: string;
  readonly city: string;
  readonly region: string;
  readonly offset: string;
  readonly label: string;
  readonly searchText: string;
}

function fold(value: string): string {
  return value
    .normalize("NFD")
    .replace(/\p{M}/gu, "")
    .replaceAll("−", "-")
    .toLowerCase()
    .trim();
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

/** Formats an IANA time zone ID for display, leading with the city name. */
export function timeZoneOption(
  zone: string,
  now = new Date(),
): TimeZoneOption {
  const segments = zone.split("/");
  const city = (segments.at(-1) ?? zone).replaceAll("_", " ");
  const region = segments.slice(0, -1).join(" – ").replaceAll("_", " ");
  const { offset, short } = isTimeZone(zone)
    ? offsetText(zone, now)
    : { offset: "", short: "" };
  const label = region ? `${city}, ${region}` : city;
  const searchText = fold(
    `${city} ${region} ${zone} ${zone.replaceAll("/", " ").replaceAll("_", " ")} ${offset} ${short}`,
  );
  return { value: zone, city, region, offset, label, searchText };
}

export function formatTimeZone(zone: string): string {
  return zone ? timeZoneOption(zone).label : "";
}

export function buildTimeZoneOptions(
  zones: readonly string[],
): readonly TimeZoneOption[] {
  const now = new Date();
  const unique = [...new Set(zones.map((zone) => zone.trim()).filter(Boolean))];
  return unique
    .map((zone) => timeZoneOption(zone, now))
    .sort(
      (a, b) =>
        a.city.localeCompare(b.city) || a.region.localeCompare(b.region),
    );
}

export function matchesTimeZoneQuery(
  option: TimeZoneOption,
  query: string,
): boolean {
  const terms = fold(query).split(/\s+/u).filter(Boolean);
  return terms.every((term) => option.searchText.includes(term));
}
