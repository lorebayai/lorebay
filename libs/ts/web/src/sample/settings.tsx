import { matchRoute, routePath, routes } from "../routes";
import type { Surface } from "../api/discovery";

import type { SettingsFrameData } from "../shell/settings-frame";
import { Button } from "@lorebay/ui/button";
import { FocusedPage } from "@lorebay/ui/focused-page";
import { Logo } from "@lorebay/ui/logo";
import { world } from "@lorebay/ui/story-data";
import { createContext, useContext, useState } from "react";
import { sharedFrame } from "./frame";
import { withStorySearch } from "./frame-search";
import {
  useSampleDestination,
  type DestinationFrame,
} from "./sample-destination";
import type { SignedInStoryReader, StorySession } from "./space-story-route";
import {
  organizationSettingsLinks,
  personalSettingsLinks,
} from "./personal-settings-links";
import { sampleBases } from "./ways-in";

export {
  organizationSettingsLinks,
  personalSettingsLinks,
  personalNamespaceSettingsLinks,
} from "./personal-settings-links";
export const rowanfieldSettingsLinks = organizationSettingsLinks(
  world.org.slug,
);

type SettingsStoryScope = {
  readerId: string;
  signedIn?: SignedInStoryReader;
  session?: StorySession;
  openRecord?: (href: string) => void;
  frame: Pick<
    SettingsFrameData,
    | "released"
    | "restrictedTo"
    | "appearance"
    | "phoneNotificationsSummary"
    | "counts"
    | "settingsNamespace"
    | "personalLinks"
    | "searchGroups"
    | "section"
    | "spaceId"
    | "spaces"
    | "namespace"
    | "viewer"
  > &
    Partial<Pick<SettingsFrameData, "onSearchSelect">>;
  follow: (href: string) => boolean;
};

export const RoutedSettingsStory = createContext<
  SettingsStoryScope | undefined
>(undefined);

export function useSettingsStoryNavigation(released?: ReadonlySet<Surface>) {
  const scope = useContext(RoutedSettingsStory);
  const record = useSampleDestination();
  const [destination, setDestination] = useState<string>();
  const origin = { session: scope?.session, signedIn: scope?.signedIn };
  const openRecord =
    scope?.openRecord ??
    ((href: string) => {
      record.open(href, { ...(scope?.frame ?? sharedFrame), released }, origin);
    });
  function navigate(href: string) {
    if (scope?.follow(href)) return;
    if (
      href.startsWith("/") &&
      matchRoute(new URL(href, sampleBases.web).pathname)
    ) {
      openRecord(href);
    } else {
      setDestination(href);
    }
  }
  return {
    scope,
    openRecord,
    recordPage: (frame: DestinationFrame) =>
      record.active ? record.render(frame, origin) : undefined,
    navigate,
    destination,
    onBack: () => {
      setDestination(undefined);
    },
  };
}

export function SettingsStoryDestination({
  href,
  onBack,
  title,
}: {
  href: string;
  onBack: () => void;
  title?: string;
}) {
  return (
    <FocusedPage
      brand={<Logo />}
      title={<h1>{title ?? routeTitle(href) ?? "Open address"}</h1>}
      description={href}
      primaryAction={<Button onClick={onBack}>Go back</Button>}
    />
  );
}

function routeTitle(href: string) {
  const target = matchRoute(new URL(href, sampleBases.web).pathname);
  return target && routes[target.id].searchName;
}

export function settingsStoryData(
  released: ReadonlySet<Surface> | undefined,
  callbacks: Pick<
    SettingsFrameData,
    "onNavigate" | "singleKeyShortcuts" | "onSingleKeyShortcutsChange"
  >,
  scope?: SettingsStoryScope,
): SettingsFrameData {
  return {
    ...sharedFrame,
    ...callbacks,
    spaces: sharedFrame.spaces.map((space) => ({ ...space, changed: false })),
    released,
    personalLinks: personalSettingsLinks,
    phoneNotificationsSummary: "Waiting on you · daily digest at 08:00",
    settingsNamespace: {
      slug: world.org.slug,
      kind: "org",
      permissions: new Set(["read_tenant"]),
    },
    onSignOut: () => {
      callbacks.onNavigate(routePath("sign_in"));
    },
    ...scope?.frame,
  };
}

export function settingsStoryFrame(
  released: Parameters<typeof settingsStoryData>[0],
  callbacks: Parameters<typeof settingsStoryData>[1],
  scope?: SettingsStoryScope,
  openRecord?: (href: string) => void,
): SettingsFrameData {
  return withStorySearch(
    settingsStoryData(released, callbacks, scope),
    openRecord,
  );
}
