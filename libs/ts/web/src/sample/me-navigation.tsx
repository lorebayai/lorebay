import { routePath } from "../routes";
import { isReleased } from "../release";
import { useContext, useEffect, useState, type ReactNode } from "react";
import type { SettingsFrameData } from "../shell/settings-frame";
import { FrameWebBase, type AppFrameProps } from "../shell/app-frame";

import {
  followSampleLink,
  packageRouteAddress,
  sampleNavigationAddress,
  sampleRouteAddress,
  useSampleDestination,
  type DestinationOrigin,
} from "./sample-destination";
import { personalSettingsLinks } from "./personal-settings-links";
import type { SignedInStoryReader } from "./space-story-route";
import { useSpaceStoryReader } from "./story-reader";
import { sampleReader, storyAppearance } from "./story-account";
import {
  storyFrameAppearance,
  useStoryAppearanceEffects,
} from "./story-appearance";
import { sampleSearchFrame, storyFrameNamespaceSettings } from "./story-frame";
import { useSpaceStorySession } from "./story-session";

type MePageComponent = typeof import("./me-page").default;

export type MeFrame = Pick<
  AppFrameProps,
  | "viewer"
  | "namespace"
  | "spaces"
  | "spaceId"
  | "section"
  | "searchGroups"
  | "counts"
  | "accountLinks"
  | "onNavigate"
  | "released"
  | "phoneNotificationsSummary"
  | "appearance"
> &
  Pick<SettingsFrameData, "settingsNamespace"> &
  Partial<Pick<SettingsFrameData, "personalLinks">> & {
    signedIn?: SignedInStoryReader;
  };

const settingsScreens = [
  "settings",
  "profile",
  "notifications",
  "appearance",
  "security",
  "sessions",
  "tokens",
] as const;

export type MeScreen = (typeof settingsScreens)[number];

const routedSettingsScreens = new Set<MeScreen>([
  "profile",
  "notifications",
  "tokens",
]);

export function useSampleMe<T extends MeFrame>(
  source: T,
  {
    routed = false,
    rawFrame = false,
    origin,
    appearanceActive = true,
  }: {
    routed?: boolean;
    rawFrame?: boolean;
    origin?: DestinationOrigin;
    appearanceActive?: boolean;
  } = {},
) {
  const base = useContext(FrameWebBase);
  const owned = useSpaceStorySession();
  const session = origin?.session ?? owned;
  const routedReader = useSpaceStoryReader();
  const reader =
    source.signedIn ??
    origin?.signedIn ??
    routedReader?.signedIn ??
    sampleReader(
      source.viewer,
      origin?.access ?? routedReader?.access,
      source.spaceId,
    );
  const recordOrigin = { ...origin, session, signedIn: reader };
  const destination = useSampleDestination<MeScreen>();
  const { screen } = destination;
  const sharedAppearance =
    isReleased("appearance", source.released) && reader
      ? storyFrameAppearance(session, reader)
      : undefined;
  const active = destination.active(source, recordOrigin);
  useStoryAppearanceEffects(
    sharedAppearance && reader && !active && (appearanceActive || screen)
      ? storyAppearance(session, reader)
      : undefined,
  );
  const current = {
    ...source,
    appearance: sharedAppearance ?? source.appearance,
  };
  const frame = rawFrame ? sampleSearchFrame(current, recordOrigin) : current;
  const recordFrame = { ...source, namespace: frame.namespace };
  const [MePage, setMePage] = useState<MePageComponent>();
  useEffect(() => {
    if (!screen || MePage) return;
    let active = true;
    void import("./me-page").then(
      (module) => {
        if (active) setMePage(() => module.default);
      },
      (error: unknown) => {
        if (active)
          setMePage(() => {
            throw error;
          });
      },
    );
    return () => {
      active = false;
    };
  }, [screen, MePage]);
  const personalLinks = { ...(frame.personalLinks ?? personalSettingsLinks) };
  const scopedLinks = frame.accountLinks?.personal;
  for (const name of Object.keys(
    personalLinks,
  ) as (keyof typeof personalLinks)[]) {
    personalLinks[name] = scopedLinks?.[name] ?? personalLinks[name];
  }
  const namespaceSettings =
    rawFrame && isReleased("namespace_settings", frame.released)
      ? storyFrameNamespaceSettings(frame, recordOrigin)
      : undefined;
  function openRecord(href: string) {
    destination.open(href, recordFrame, recordOrigin);
  }
  function navigate(address: string) {
    const target = sampleNavigationAddress(base, address, frame);
    if (target) navigatePackage(target.href);
  }
  function navigateMounted(href: string) {
    const target = sampleRouteAddress(base, href, frame);
    if (target) navigatePackage(target.href);
  }
  function navigatePackage(href: string) {
    if (!packageRouteAddress(href, frame)) return;
    const next = isReleased("me_tab", frame.released)
      ? settingsScreens.find(
          (name) =>
            personalLinks[name] === href &&
            (!routed ||
              screen !== undefined ||
              !routedSettingsScreens.has(name)),
        )
      : undefined;
    if (next) destination.openScreen(next);
    else if (
      href ===
        (namespaceSettings &&
          routePath("namespace_settings", {
            namespace: namespaceSettings.slug,
          })) ||
      (screen && href.startsWith("/") && !href.startsWith("//"))
    )
      openRecord(href);
    else frame.onNavigate(href);
  }
  const record = destination.render(recordFrame, recordOrigin);
  const me = MePage && screen && (
    <MePage
      frame={frame}
      personalLinks={personalLinks}
      screen={screen}
      origin={recordOrigin}
      onNavigate={navigate}
      openRecord={openRecord}
      recordActive={active}
      record={record}
    />
  );
  function followPersonalLink(href: string) {
    if (
      !packageRouteAddress(href, frame) ||
      !isReleased("me_tab", frame.released) ||
      !settingsScreens.some((name) => personalLinks[name] === href)
    )
      return false;
    navigatePackage(href);
    return true;
  }
  function linksToMe(
    children: ReactNode,
    followRetained?: (href: string) => boolean,
  ) {
    return (
      <div
        style={{ display: "contents" }}
        onClick={(event) => {
          followSampleLink(
            event,
            (href) => {
              const target = sampleRouteAddress(base, href, frame);
              return Boolean(
                target &&
                (followRetained?.(target.href) ||
                  followPersonalLink(target.href)),
              );
            },
            true,
          );
        }}
      >
        {children}
      </div>
    );
  }
  return {
    frame,
    navigate,
    navigatePackage,
    navigateMounted,
    linksToMe,
    followPersonalLink,
    openRecord,
    page: me || (active ? record : undefined),
    record,
    active: Boolean(me) || active,
    session,
    signedIn: reader,
  };
}
