import { browserTimeZone, formats, type Formats } from "@lorebay/ui/format";
import { useHydrated } from "../auth/auth-forms";

export function useSecondStepClock(locale: string, profileZone?: string) {
  const hydrated = useHydrated();
  const zone = profileZone || (hydrated ? browserTimeZone() : undefined);
  return { format: formats(locale, zone || "UTC"), hasTimeZone: Boolean(zone) };
}

export function formatSecondStepRetry(
  format: Formats,
  hasTimeZone: boolean,
  retryAt?: string,
): string | undefined {
  if (!retryAt) return undefined;
  const parsed = Date.parse(retryAt);
  if (!Number.isFinite(parsed)) return undefined;
  const at = Math.ceil(parsed / 60_000) * 60_000;
  const clock =
    format.isoDay(at) === format.isoDay(Date.now())
      ? format.time(at)
      : format.dateTime(at, { dateStyle: "medium", timeStyle: "short" });
  return `⁨${hasTimeZone ? clock : `${clock} UTC`}⁩`;
}
