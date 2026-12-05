import type { Request } from "../../../spaces/requests/request";

export type DigestFrequency = "daily" | "weekly";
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

export type PreviewAgent = {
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

export function digestTime(time: number) {
  const hours = String(Math.floor(time / 60)).padStart(2, "0");
  const minutes = String(time % 60).padStart(2, "0");
  return `${hours}:${minutes}`;
}

export const frequencyLabels = {
  daily: "Daily",
  weekly: "Weekly on Monday",
} as const;
