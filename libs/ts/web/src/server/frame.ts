import "server-only";

import { host } from "@host";
import { cache } from "react";
import type { z } from "zod";

import { getAppearance, getProfile } from "../api/accounts";
import { releasedSurfaces } from "../api/discovery";
import { getInboxCounts } from "../api/notifications";
import { listRequests } from "../api/requests";
import { listSpaces } from "../api/spaces";
import { isRouteId, routePath } from "../routes";
import type { AppFrameProps } from "../shell/app-frame";
import { requestAddress, webAddress } from "./address";
import { call } from "./caller";
import { readDiscovery } from "./discovery";
import { pageNamespace } from "./namespace";
import { endSessionOnRefusal } from "./session";

export type FrameData = Pick<
  AppFrameProps,
  | "namespace"
  | "viewer"
  | "counts"
  | "spaces"
  | "singleKeyShortcuts"
  | "released"
  | "restrictedTo"
>;

function initials(name: string, limit: number): string {
  return name
    .trim()
    .split(/\s+/u)
    .slice(0, limit)
    .map((word) => Array.from(word)[0])
    .join("")
    .toUpperCase();
}

async function readAllSpaces(
  namespace: string,
): Promise<z.output<typeof listSpaces.answer>["items"]> {
  const spaces: z.output<typeof listSpaces.answer>["items"] = [];
  let cursor: string | undefined;
  do {
    const page = await call(listSpaces, { namespace, limit: 100, cursor });
    spaces.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return spaces;
}

/** Shares the app frame's account and namespace reads on one request. */
export const readFrame = cache(async (): Promise<FrameData> => {
  const address = await requestAddress();
  function onRefusal(error: unknown): never {
    endSessionOnRefusal(error, address);
    throw error;
  }

  const [profile, singleKeyShortcuts, discovery, namespace] = await Promise.all(
    [
      call(getProfile, {}).catch(onRefusal),
      call(getAppearance, {}).then(
        (appearance) => appearance.single_key_shortcuts,
        (error: unknown) => {
          endSessionOnRefusal(error, address);
          return false;
        },
      ),
      readDiscovery().catch(onRefusal),
      pageNamespace().catch(onRefusal),
    ],
  );
  const [inbox, waiting, spaces] = await Promise.all([
    call(getInboxCounts, { namespace: namespace.slug }).catch(onRefusal),
    call(listRequests, {
      namespace: namespace.slug,
      view: "waiting",
      limit: 1,
    }).catch(onRefusal),
    readAllSpaces(namespace.slug).catch(onRefusal),
  ]);
  const released = releasedSurfaces(discovery);
  const restrictedTo =
    host
      .restrictedTo?.({
        surfaces: released,
        capabilities: discovery.capabilities,
        namespace,
        space: null,
      })
      ?.entries.filter(isRouteId) ?? null;

  return {
    namespace: {
      name: namespace.name,
      initial: initials(namespace.name, 1),
      href: webAddress(
        host.bases,
        routePath("namespace", { namespace: namespace.slug }),
      ).href,
    },
    viewer: {
      name: profile.name,
      email: profile.email ?? "",
      initial: initials(profile.name, 2),
    },
    counts: {
      unread: inbox.unread,
      waiting: Object.values(waiting.counts).reduce(
        (total, count) => total + count,
        0,
      ),
      spaces: waiting.counts,
    },
    spaces: spaces.map(({ id, slug, name, role }) => ({
      id,
      name,
      icon: "layers",
      tint: 1,
      href: webAddress(
        host.bases,
        routePath("space", { namespace: namespace.slug, space: slug }),
      ).href,
      waiting: waiting.counts[id] ?? 0,
      changed: false,
      lead: role === "owner" || role === "admin",
    })),
    singleKeyShortcuts,
    released,
    restrictedTo,
  };
});
