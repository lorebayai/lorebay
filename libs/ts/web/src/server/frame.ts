import "server-only";

import { host } from "@host";
import { getLocale, getTranslations } from "next-intl/server";

import type { HostPageRoute } from "../host";
import { modeRedirect } from "../routes/page-navigation";
import { cache } from "react";

import { getProfile } from "../api/accounts";
import { isMemberSpace, listSpaces, type ListedSpace } from "../api/spaces";
import { isReleased } from "../capabilities";
import { routePath } from "../routes";
import type { AppFrameProps } from "../shell/app-frame";
import type { RootAppearance } from "../shell/appearance";
import { routeIsVisible } from "../shell/route-navigation";
import { slotContext } from "../slots";
import {
  readInboxDocumentRestriction,
  requestAddress,
  webAddress,
} from "./address";
import { call } from "./caller";
import { readAppearance } from "./appearance";
import { configuredLocales } from "./configured-locales";
import { readDiscovery, readReleasedSurfaces } from "./discovery";
import {
  frameAvailability,
  personalFrameMode,
  readFrameCounts,
} from "./frame-counts";
import { pageNamespace } from "./namespace";
import { readPageNames } from "./page-names";
import { readPageRoutes } from "./page-routes";
import { endSessionOnRefusal } from "./session";
import { namespaceSettingsStart } from "./settings";

export type FrameData = Pick<
  AppFrameProps,
  | "namespace"
  | "viewer"
  | "counts"
  | "spaces"
  | "singleKeyShortcuts"
  | "helpEmail"
  | "released"
  | "multipleLanguages"
  | "restrictedTo"
  | "navItems"
  | "personalSettingsNavItems"
  | "namespaceMenuEnd"
  | "frameDialogs"
> & {
  hostPages: readonly HostPageRoute[];
  pageNames: Readonly<Record<string, string>>;
  rootAppearance?: RootAppearance;
};

const graphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

function firstGrapheme(word: string): string {
  return (
    graphemeSegmenter.segment(word)[Symbol.iterator]().next().value?.segment ??
    ""
  );
}

function initials(name: string, limit: number): string {
  const trimmed = name.trim();
  if (!trimmed) return "";
  if (!/^[\p{Script=Latin}\p{Mark}\s'’-]+$/u.test(trimmed)) {
    return firstGrapheme(trimmed).toUpperCase();
  }
  return trimmed
    .split(/\s+/u)
    .filter(Boolean)
    .slice(0, limit)
    .map(firstGrapheme)
    .join("")
    .toUpperCase();
}

export const readSpaceDirectory = cache(
  async (namespace: string, view?: "archived"): Promise<ListedSpace[]> => {
    const spaces: ListedSpace[] = [];
    let cursor: string | undefined;
    do {
      const page = await call(listSpaces, {
        namespace,
        limit: 100,
        cursor,
        view,
      });
      spaces.push(...page.items);
      cursor = page.next_cursor ?? undefined;
    } while (cursor !== undefined);
    return spaces;
  },
);

export const readAllSpaces = cache(
  async (namespace: string, view?: "archived") =>
    (await readSpaceDirectory(namespace, view)).filter(isMemberSpace),
);

export const readProfile = cache(() => call(getProfile, {}));

export async function readFrameTimeZone(released?: ReadonlySet<string>) {
  return isReleased("profile", released ?? (await readReleasedSurfaces()))
    ? (await readProfile()).time_zone
    : "UTC";
}

type FrameProjection = { frame: FrameData; spacesComplete: boolean };

export const readFrameProjection = cache(async (): Promise<FrameProjection> => {
  const address = await requestAddress();
  function onRefusal(error: unknown): never {
    endSessionOnRefusal(error, address);
    throw error;
  }

  const [discovery, namespace, restriction] = await Promise.all([
    readDiscovery().catch(onRefusal),
    pageNamespace().catch(onRefusal),
    readInboxDocumentRestriction(),
  ]);
  const locale = await getLocale();
  const t = await getTranslations();
  const availability = frameAvailability(
    discovery,
    namespace,
    locale,
    restriction === "denied",
  );
  const { released, restrictedTo } = availability;
  const ctx = slotContext(discovery, namespace, null, locale);
  const mode = personalFrameMode(discovery, namespace, locale);
  const profileAvailable = isReleased("profile", released);
  const multipleLanguages = configuredLocales().length > 1;
  const appearanceAvailable =
    profileAvailable ||
    isReleased("appearance", released) ||
    isReleased("single_key_shortcuts", released);
  const [profile, appearance, frameCounts, spaces, logo] = await Promise.all([
    profileAvailable ? readProfile().catch(onRefusal) : undefined,
    appearanceAvailable
      ? readAppearance().catch((error: unknown) => {
          endSessionOnRefusal(error, address);
          return undefined;
        })
      : undefined,
    readFrameCounts(namespace.slug, availability).catch(onRefusal),
    availability.spaces ? readAllSpaces(namespace.slug).catch(onRefusal) : [],
    Promise.resolve()
      .then(() => host.namespaceLogo?.(namespace.id))
      .catch((error: unknown) => {
        endSessionOnRefusal(error, address);
        return undefined;
      }),
  ]);
  const singleKeyShortcuts = appearance?.single_key_shortcuts ?? false;
  const rootAppearance =
    isReleased("appearance", released) && appearance
      ? {
          theme: appearance.theme,
          motion: appearance.motion,
          text: appearance.text,
          underline_links: appearance.underline_links,
        }
      : undefined;
  const { changedSpaces, ...counts } = frameCounts;

  const pageRoutes = readPageRoutes();
  const settingsNavigation = { released, restrictedTo, pageRoutes };
  const settingsStart =
    routeIsVisible(settingsNavigation, "namespace_settings") &&
    namespace.permissions.has("read_tenant")
      ? namespaceSettingsStart(
          settingsNavigation,
          namespace,
          host.slots.settingsNavItems?.(ctx) ?? [],
        )
      : null;

  const personalSettingsNavItems = (
    host.slots.settingsNavItems?.(slotContext(discovery, null, null, locale)) ??
    []
  ).filter(
    ({ id }) =>
      mode == null ||
      (mode.entries.includes(id) && modeRedirect(mode, id) === undefined),
  );

  const changed = new Set(changedSpaces);
  const frame: FrameData = {
    // A function can't cross to the browser, which gets the worded names in `pageNames`.
    hostPages: host.routes.flatMap((entry) =>
      "handler" in entry ? [] : [{ ...entry, searchName: undefined }],
    ),
    pageNames: readPageNames(locale),
    namespace: {
      id: namespace.id,
      slug: namespace.slug,
      name: namespace.name,
      person: namespace.person_name,
      initial: initials(namespace.person_name ?? namespace.name, 1),
      logo: logo ?? undefined,
      href: webAddress(
        host.bases,
        routePath("namespace", { namespace: namespace.slug }),
      ).href,
      ...(settingsStart
        ? {
            settingsHref: webAddress(
              host.bases,
              routePath("namespace_settings", { namespace: namespace.slug }),
            ).href,
          }
        : {}),
    },
    viewer: {
      name: profile?.name ?? t("web.shell.frame.accountFallback"),
      email: profile?.email ?? "",
      username: profile?.username,
      initial: initials(
        profile?.name ?? t("web.shell.frame.accountFallback"),
        profile ? 2 : 1,
      ),
    },
    counts,
    spaces: spaces.map(({ id, slug, name, role, counts: members }) => ({
      id,
      name,
      icon: "layers",
      tint: 1,
      href: webAddress(
        host.bases,
        routePath("space", { namespace: namespace.slug, space: slug }),
      ).href,
      waiting: counts.spaces[id] ?? 0,
      changed: changed.has(id),
      lead: role === "owner" || role === "admin",
      peopleCount: members.people,
      agentCount: members.agents,
    })),
    singleKeyShortcuts,
    rootAppearance,
    multipleLanguages,
    helpEmail: discovery.help_email || undefined,
    released,
    restrictedTo,
    navItems: (host.slots.navItems?.(ctx) ?? []).filter(
      ({ id }) =>
        mode == null ||
        (mode.entries.includes(id) && modeRedirect(mode, id) === undefined),
    ),
    personalSettingsNavItems,
    namespaceMenuEnd: host.slots.namespaceMenuEnd?.(ctx),
    frameDialogs: host.slots.frameDialogs?.(ctx),
  };
  return { frame, spacesComplete: availability.spaces };
});

/** Shares the app frame's account and namespace reads on one request. */
export const readFrame = cache(
  async (): Promise<FrameData> => (await readFrameProjection()).frame,
);
