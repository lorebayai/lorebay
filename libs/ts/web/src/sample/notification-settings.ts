import { routePath } from "../routes";
import type { Request } from "../views/spaces/requests/request";
import type {
  MutedItem,
  NotificationExample,
  NotificationPreferences,
} from "../views/catch-up/notifications/notification-settings/model";
import { agent, world } from "@lorebay/ui/story-data";
import { requests, spaceNames } from "./inbox";

const request = (requests as readonly Request[]).find(
  ({ id }) => id === "R-31",
);
const asker = agent(request?.asker ?? "");
const harbor = agent("Harbor");
const goal = world.goals.find(({ key }) => key === "G-2");
if (!request || !asker || !harbor || !goal) {
  throw new Error("The Rowanfield notification examples are missing.");
}

const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

export const notificationExample: NotificationExample = {
  request,
  digest: {
    titles: {
      daily: "Your Rowanfield digest for Nov 20",
      weekly: "Your weekly Rowanfield digest for Nov 23",
    },
    row: {
      title: "T-41 Refunds batch 3",
      href: routePath("request_link", { token: "7hq2xk4p" }),
      blocking: true,
      wait: "25 min",
      detail:
        'Harbor asks: "Order #4821 is $640, over the $500 cap. Refund in full?"',
    },
  },
  agent: { ...asker, tone: tones[asker.tint] },
  organization: world.org.name,
  recipient: world.me.name,
  space: spaceNames[request.target.spaceId],
  blockingSince: "14:35 Berlin time",
};

export const notificationPreferences: NotificationPreferences = {
  requestEmails: true,
  digest: {
    enabled: true,
    frequency: "daily",
    time: 8 * 60,
    timeZone: "Berlin",
    skipQuiet: true,
  },
};

export const notificationMutes: readonly MutedItem[] = [
  {
    id: harbor.id,
    kind: "agent",
    name: harbor.name,
    harness: harbor.harness,
    label: harbor.vendor,
    tone: tones[harbor.tint],
  },
  { id: goal.key, kind: "goal", name: goal.name, key: goal.key },
];

export const worstCaseNotificationMutes: readonly MutedItem[] =
  notificationMutes.map((item) =>
    item.kind === "agent"
      ? { ...item, name: `${item.name} · ${world.worstCase.longNonLatinName}` }
      : item,
  );
