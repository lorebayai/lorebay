import { formats } from "@lorebay/ui/format";
import type { NotificationSettings } from "../../../../api/notifications";
import type { Request } from "../../../spaces/requests/request";

type DigestFrequency = "daily" | "weekly";
export type NotificationPreview = "request" | "digest";

export type NotificationPreferences = {
  requestEmails: boolean;
  digest: {
    enabled: boolean;
    frequency: DigestFrequency;
    time: number;
    timeZone: string;
    skipQuiet: boolean;
  };
};

type PreviewAgent = {
  name: string;
  vendor: string;
  sponsor: string;
  tone?: "tint-1" | "tint-2" | "tint-3";
};

export type NotificationExample = {
  request: Request;
  digest: {
    titles: Record<DigestFrequency, string>;
    row: {
      title: string;
      href: string;
      blocking: boolean;
      wait: string;
      detail: string;
    };
  };
  recipient: string;
  organization: string;
  space?: string;
  agent: PreviewAgent;
  blockingSince?: string;
  hasAgentChat?: boolean;
};

export type MutedItem =
  | {
      id: string;
      kind: "agent";
      name: string;
      harness: string;
      label: string;
      tone?: PreviewAgent["tone"];
    }
  | { id: string; kind: "goal"; name: string; key: string };

export function digestTime(time: number, locale: string) {
  const hours = String(Math.floor(time / 60)).padStart(2, "0");
  const minutes = String(time % 60).padStart(2, "0");
  return formats(locale, "UTC").clockTime(`${hours}:${minutes}`);
}

export function parseDigestHour(hour: string): number {
  const match = /^([01][0-9]|2[0-3]):00$/.exec(hour);
  return match ? Number(match[1]) * 60 : 8 * 60;
}

export function formatDigestHour(time: number): string | null {
  if (
    !Number.isInteger(time) ||
    time < 0 ||
    time >= 24 * 60 ||
    time % 60 !== 0
  ) {
    return null;
  }
  return `${String(time / 60).padStart(2, "0")}:00`;
}

export function preferencesFromSettings(
  settings: NotificationSettings,
): NotificationPreferences {
  return {
    requestEmails: settings.waiting_on_you === "on",
    digest: {
      enabled: settings.digest.frequency !== "off",
      frequency: settings.digest.frequency === "weekly" ? "weekly" : "daily",
      time: parseDigestHour(settings.digest.hour),
      timeZone: settings.digest.time_zone,
      skipQuiet: settings.digest.skip_quiet_days === "on",
    },
  };
}

export function notificationSummary(
  settings: NotificationSettings,
  locale: string,
): string {
  const requestPart =
    settings.waiting_on_you === "on" ? "Waiting on you" : "Request emails off";
  const digestPart =
    settings.digest.frequency === "off"
      ? "Digest off"
      : `${settings.digest.frequency} digest at ${formats(locale, "UTC").clockTime(settings.digest.hour)}`;
  return `${requestPart} · ${digestPart}`;
}

export const frequencyLabels = {
  daily: "Daily",
  weekly: "Weekly on Monday",
} as const;
