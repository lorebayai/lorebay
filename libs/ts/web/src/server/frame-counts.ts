import "server-only";

import { host } from "@host";
import { cache } from "react";

import type { Discovery } from "../api/discovery";
import { getInboxCounts } from "../api/notifications";
import { listRequests } from "../api/requests";
import { isReleased, releasedSurfaces } from "../capabilities";
import { isRouteId, routes } from "../routes";
import { call } from "./caller";
import type { PageNamespace } from "./namespace";

export function frameAvailability(
  discovery: Discovery,
  namespace: PageNamespace,
  inboxDenied = false,
) {
  const released = releasedSurfaces(discovery);
  const mode = personalFrameMode(discovery, namespace);
  const entries = visibleModeEntries(mode) ?? null;
  const restrictedTo = inboxDenied
    ? (entries ?? Object.keys(routes).filter(isRouteId)).filter(
        (id) => id !== "inbox",
      )
    : entries;
  const inbox =
    isReleased("inbox", released) &&
    (restrictedTo == null || restrictedTo.includes("inbox"));
  const spaces =
    isReleased("space_pages", released) &&
    (restrictedTo == null ||
      restrictedTo.includes("namespace") ||
      restrictedTo.some(
        (id) =>
          routes[id].nav === "spaces" &&
          isReleased(routes[id].surface, released),
      ));
  return { released, restrictedTo, inbox, spaces };
}

export const personalFrameMode = cache(
  (discovery: Discovery, namespace: PageNamespace) =>
    host.restrictedTo?.({
      surfaces: releasedSurfaces(discovery),
      capabilities: discovery.capabilities,
      namespace,
      space: null,
    }),
);

export function visibleModeEntries(
  mode: ReturnType<NonNullable<typeof host.restrictedTo>> | undefined,
) {
  return mode?.entries
    .filter(isRouteId)
    .filter((id) => mode.redirects[id] === undefined);
}

export async function readFrameCounts(
  namespace: string,
  availability: Pick<ReturnType<typeof frameAvailability>, "inbox" | "spaces">,
) {
  const [inbox, requests] = await Promise.all([
    availability.inbox ? call(getInboxCounts, { namespace }) : undefined,
    availability.inbox || availability.spaces
      ? call(listRequests, { namespace, view: "waiting", limit: 1 })
      : undefined,
  ]);
  const spaces = requests?.counts ?? {};
  return {
    unread: inbox?.unread ?? 0,
    waiting: availability.inbox
      ? (requests?.head?.total ??
        Object.values(spaces).reduce((total, count) => total + count, 0))
      : 0,
    spaces,
  };
}
