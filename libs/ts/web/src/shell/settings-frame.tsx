"use client";

import { IconButton } from "@lorebay/ui/icon-button";
import {
  SettingsHandoff,
  SettingsLayout,
  SettingsOrganizationIndex,
  type SettingsHandoffProps,
  type SettingsIndexSection,
} from "@lorebay/ui/settings-layout";
import {
  namespaceSettingsSections,
  SettingsNav,
  type SettingsNavAccount,
  type SettingsNavExternal,
  type SettingsNavSection,
} from "@lorebay/ui/settings-nav";
import { UserMenuMe, type UserMenuMeLabels } from "@lorebay/ui/user-menu";
import { ArrowLeft, SlidersHorizontal } from "lucide-react";
import {
  createContext,
  useContext,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";
import { isReleased } from "../capabilities";
import { routes, type RouteId } from "../routes";
import type { NavEntry } from "../slots";
import {
  AppFrame,
  FrameWebBase,
  type AppFrameProps,
  type FramePersonalLinks,
} from "./app-frame";
import { CachedAccountContext, CachedAccountNotice } from "./cached-account";
import {
  allowedRouteHref,
  basedRouteHref,
  isPlainLinkClick,
  routeIsVisible,
} from "./route-navigation";
import { SettingsSheet } from "./settings-sheet";
import { FrameContext } from "./frame-context";
import { OfflineNotice } from "./state-view";
import styles from "./settings-frame.module.css";

export type SettingsFrameData = Omit<
  AppFrameProps,
  | "area"
  | "children"
  | "title"
  | "hideDesktopHeader"
  | "scrollPhoneWorkspace"
  | "scrollDesktopNavigation"
  | "settingsNavigation"
  | "accountLinks"
> & {
  personalLinks: Partial<FramePersonalLinks>;
  /** The server's entries for the settings this frame draws. */
  settingsNavItems?: readonly NavEntry[];
  settingsNamespace?: {
    slug: string;
    kind: "org" | "personal";
    permissions: ReadonlySet<string>;
  };
};

/** Combines settings permissions with the namespace already resolved for the page. */
export function currentSettingsNamespace({
  namespace,
  settingsNamespace,
}: Pick<SettingsFrameData, "namespace" | "settingsNamespace">) {
  return settingsNamespace && { ...namespace, ...settingsNamespace };
}

type SettingsIndex = "me" | "namespace";
type SettingsScreen = SettingsNavSection | `host:${string}`;
let settingsTransition: ViewTransition | undefined;

export const settingsCompactViewport =
  "(width <= 640px), (width < 1024px) and (height <= 500px), (width <= 1024px) and (height <= 480px)";

export type SettingsFrameProps = SettingsFrameData & {
  screen?: SettingsScreen;
  composition?: "shell" | "organization";
  title: string;
  description?: ReactNode;
  headerAction?: ReactNode | ((viewport: { compact: boolean }) => ReactNode);
  hideHeading?: boolean;
  unavailable?: boolean;
  initialIndex?: SettingsIndex;
  handoff?: Pick<SettingsHandoffProps, "icon" | "message" | "action"> & {
    offline?: { onRetry: () => void };
  };
  phoneIndex?: SettingsIndex | null;
  onPhoneIndexChange?: (index: SettingsIndex | null) => void;
  pluginCommandsHref?: string;
  children: ReactNode | ((viewport: { compact: boolean }) => ReactNode);
};

const personalSections = [
  { id: "profile", link: "profile" },
  { id: "sign-in-and-security", link: "security" },
  { id: "notifications", link: "notifications" },
  { id: "appearance", link: "appearance" },
  { id: "tokens", link: "tokens" },
  { id: "webhooks", link: "webhooks" },
] as const satisfies readonly {
  id: SettingsNavSection;
  link: keyof FramePersonalLinks;
}[];

const personalRoutes: Readonly<Record<keyof FramePersonalLinks, RouteId>> = {
  settings: "settings",
  profile: "settings_profile",
  notifications: "settings_notifications",
  security: "settings_security",
  sessions: "settings_security",
  appearance: "settings_appearance",
  tokens: "settings_tokens",
  webhooks: "settings_webhooks",
  home: "home",
  feed: "feed",
  agents: "my_agents",
  inbox: "inbox",
};

const namespaceSections = [
  { id: "members", route: "members" },
  { id: "audit-log", route: "audit_log" },
  { id: "agents", route: "agent_registry" },
] as const satisfies readonly { id: SettingsNavSection; route: RouteId }[];

const themes = { light: "Light", dark: "Dark", system: "Match my device" };
const meLabels: UserMenuMeLabels = {
  navigation: "Your account",
  agents: "My agents",
  notifications: "Notifications",
  appearance: "Appearance",
  sessions: "Where you’re signed in",
  help: "Help",
  signOut: "Sign out",
  computerOnly: "Tokens and account deletion are on a computer.",
  themes,
  themeChoices: themes,
};

export const SettingsAddressVisit = createContext(false);

export function SettingsFrame({
  screen,
  composition = "shell",
  title,
  description,
  settingsNamespace,
  personalLinks,
  headerAction,
  hideHeading,
  unavailable = false,
  initialIndex,
  handoff,
  phoneIndex,
  onPhoneIndexChange,
  pluginCommandsHref,
  children,
  ...frame
}: SettingsFrameProps) {
  const webBase = useContext(FrameWebBase);
  const controller = useContext(FrameContext);
  const cachedAccount = useContext(CachedAccountContext);
  const origin = useRef<HTMLElement | null>(null);
  const {
    released,
    restrictedTo,
    settingsNavItems,
    viewer,
    namespace,
    counts,
    phoneNotificationsSummary,
    onNavigate,
    onSignOut,
  } = frame;
  const navigation = { released, restrictedTo };
  const activeNamespace = currentSettingsNamespace({
    namespace,
    settingsNamespace,
  });
  const inNamespace =
    composition === "organization" ||
    namespaceSections.some(({ id }) => id === screen);
  const namespaceSettingsLabel = `${namespace.name} settings`;
  const [visit, setVisit] = useState(() => ({
    index: initialIndex ?? null,
    scope: namespace.href,
  }));
  if (visit.scope !== namespace.href) {
    setVisit({
      index: visit.index === "me" ? "me" : null,
      scope: namespace.href,
    });
  }
  const index = phoneIndex === undefined ? visit.index : phoneIndex;
  const allowedRoute = (id: RouteId) => routeIsVisible(navigation, id);
  const personal: Partial<FramePersonalLinks> = {};
  for (const link of Object.keys(
    personalRoutes,
  ) as (keyof FramePersonalLinks)[]) {
    const href = personalHref(link);
    if (href) personal[link] = href;
  }
  const visiblePersonal = personalSections.filter(({ link }) => personal[link]);
  const visibleNamespace =
    activeNamespace?.kind === "org"
      ? namespaceSections.filter(({ route }) => {
          const { audience } = routes[route];
          return (
            allowedRoute(route) &&
            (typeof audience !== "object" ||
              activeNamespace.permissions.has(audience.permission))
          );
        })
      : [];
  const externals: SettingsNavExternal[] = [];
  if (!inNamespace) {
    if (allowedRoute("api_reference")) externals.push("api-reference");
    if (
      restrictedTo == null &&
      pluginCommandsHref &&
      isReleased("profile", released)
    )
      externals.push("plugin-commands");
  }
  const account: SettingsNavAccount = inNamespace
    ? {
        kind: "namespace",
        name: namespace.name,
        initial: namespace.initial,
        caption:
          activeNamespace?.kind === "personal" ? "Personal namespace" : "Org",
      }
    : { kind: "person", name: viewer.name, initial: viewer.initial };

  function setIndex(next: SettingsIndex | null) {
    if (phoneIndex === undefined)
      setVisit({ index: next, scope: namespace.href });
    onPhoneIndexChange?.(next);
  }

  function openIndex(next: SettingsIndex, invoker: HTMLElement) {
    origin.current = invoker;
    setIndex(next);
  }

  function follow(event: MouseEvent, href: string) {
    if (!isPlainLinkClick(event)) return;
    event.preventDefault();
    changePage(event, "settings-open", async () => {
      setIndex(null);
      if (controller?.navigate) await controller.navigate(href);
      else onNavigate(href);
    });
  }

  function changePage(
    event: MouseEvent,
    direction: "settings-open" | "settings-close",
    update: () => void | Promise<void>,
  ) {
    settingsTransition?.skipTransition();
    settingsTransition = undefined;
    if (
      event.detail === 0 ||
      !window.matchMedia(settingsCompactViewport).matches ||
      window.matchMedia("(prefers-reduced-motion: reduce)").matches ||
      document.documentElement.dataset.motion === "reduce" ||
      !Reflect.has(document, "startViewTransition")
    ) {
      void update();
      return;
    }
    const transition = document.startViewTransition({
      types: [direction],
      update: async () => {
        await flushSync(update);
      },
    });
    settingsTransition = transition;
    void transition.ready.catch(() => {
      transition.skipTransition();
    });
    void transition.finished.catch(console.error).finally(() => {
      if (settingsTransition === transition) settingsTransition = undefined;
    });
  }

  function personalHref(link: keyof FramePersonalLinks) {
    const route = personalRoutes[link];
    const supplied =
      personalLinks[link] ??
      (link === "sessions" ? personalLinks.security : undefined);
    return allowedRouteHref(
      webBase,
      navigation,
      supplied ?? basedRouteHref(webBase, route),
      route,
    );
  }

  const hasSidebar =
    (inNamespace ? visibleNamespace : visiblePersonal).length > 0 ||
    (settingsNavItems?.length ?? 0) > 0 ||
    externals.length > 0;

  function settingsNav() {
    return (
      <SettingsNav
        className={styles.sidebar}
        account={account}
        sections={(inNamespace ? visibleNamespace : visiblePersonal).map(
          ({ id }) => id,
        )}
        entries={(settingsNavItems ?? []).map(({ id, label }) => ({
          id: `host:${id}`,
          label,
          icon: SlidersHorizontal,
        }))}
        externals={externals}
        current={unavailable ? undefined : screen}
        onSelect={(id) => {
          const hostEntry = settingsNavItems?.find(
            (entry) => `host:${entry.id}` === id,
          );
          if (hostEntry) {
            setIndex(null);
            onNavigate(hostEntry.href);
            return;
          }
          const entry = visibleNamespace.find((entry) => entry.id === id);
          const personalEntry = visiblePersonal.find(
            (entry) => entry.id === id,
          );
          const href = inNamespace
            ? entry &&
              activeNamespace &&
              basedRouteHref(webBase, entry.route, {
                namespace: activeNamespace.slug,
              })
            : personalEntry && personal[personalEntry.link];
          if (href) {
            setIndex(null);
            onNavigate(href);
          }
        }}
        onOpenExternal={(destination) => {
          if (!externals.includes(destination)) return;
          const href =
            destination === "api-reference"
              ? basedRouteHref(webBase, "api_reference")
              : pluginCommandsHref;
          if (href) onNavigate(href);
        }}
      />
    );
  }

  const indexSections: SettingsIndexSection[] = visibleNamespace.flatMap(
    ({ id, route }) => {
      const section = namespaceSettingsSections.find((core) => core.id === id);
      const href =
        activeNamespace &&
        basedRouteHref(webBase, route, { namespace: activeNamespace.slug });
      return section && href ? [{ ...section, href }] : [];
    },
  );
  if (inNamespace)
    for (const { id, label, href } of settingsNavItems ?? [])
      indexSections.push({
        id: `host:${id}`,
        label,
        icon: SlidersHorizontal,
        href,
      });
  const canOpenNamespace =
    !unavailable &&
    allowedRoute("namespace_settings") &&
    activeNamespace?.permissions.has("read_tenant") &&
    indexSections.length > 0;
  const computerOnly = [
    ...(visibleNamespace.some(({ id }) => id === "members") &&
    allowedRoute("member") &&
    activeNamespace?.permissions.has("manage_members")
      ? ["role changes", "removal"]
      : []),
    ...(visibleNamespace.some(({ id }) => id === "audit-log")
      ? ["the audit log"]
      : []),
    ...(visibleNamespace.some(({ id }) => id === "agents") ? ["Agents"] : []),
  ];
  return (
    <div className={styles.frame}>
      <AppFrame
        {...frame}
        area="settings"
        title={
          unavailable
            ? undefined
            : inNamespace
              ? namespaceSettingsLabel
              : "Settings"
        }
        breadcrumb={
          unavailable
            ? undefined
            : {
                ancestors: [],
                prefix: inNamespace ? namespaceSettingsLabel : "Settings",
                current: title,
              }
        }
        hideDesktopHeader={unavailable}
        scrollPhoneWorkspace
        scrollDesktopNavigation
        accountLinks={{ personal }}
        settingsNavigation={{
          sidebar: unavailable || !hasSidebar ? undefined : settingsNav(),
          current: unavailable ? false : "me",
          onOpenMe: (invoker) => {
            openIndex("me", invoker);
          },
        }}
      >
        {({ compact, openHelp }) => {
          const inlineIndex =
            compact && index === "namespace" && canOpenNamespace;
          const showHandoff = compact && !inlineIndex && handoff;
          const backIndex =
            inNamespace && canOpenNamespace ? "namespace" : "me";
          const page =
            typeof children === "function" ? children({ compact }) : children;
          return (
            <>
              {unavailable ? (
                page
              ) : (
                <SettingsLayout
                  composition={inlineIndex ? "shell" : composition}
                  compact={compact}
                  title={inlineIndex ? namespaceSettingsLabel : title}
                  description={inlineIndex ? undefined : description}
                  headerAction={
                    typeof headerAction === "function"
                      ? headerAction({ compact })
                      : headerAction
                  }
                  hideHeading={!inlineIndex && hideHeading}
                  back={
                    !inlineIndex && (
                      <IconButton
                        className={styles.back}
                        label="Back"
                        icon={ArrowLeft}
                        onClick={(event) => {
                          const invoker = event.currentTarget;
                          changePage(event, "settings-close", () => {
                            openIndex(backIndex, invoker);
                          });
                        }}
                      />
                    )
                  }
                >
                  {inlineIndex ? (
                    <SettingsOrganizationIndex
                      label={namespaceSettingsLabel}
                      current={screen}
                      sections={indexSections}
                      requests={
                        personal.inbox
                          ? { href: personal.inbox, count: counts.waiting }
                          : undefined
                      }
                      computerOnly={computerOnly}
                      onFollow={follow}
                    />
                  ) : showHandoff ? (
                    <>
                      {showHandoff.offline &&
                        (cachedAccount ? (
                          <CachedAccountNotice
                            onRetry={showHandoff.offline.onRetry}
                          />
                        ) : (
                          <OfflineNotice onRetry={showHandoff.offline.onRetry}>
                            {inNamespace
                              ? undefined
                              : "You’re offline. Changes are unavailable until you reconnect."}
                          </OfflineNotice>
                        ))}
                      <SettingsHandoff
                        icon={showHandoff.icon}
                        message={showHandoff.message}
                        action={showHandoff.action}
                        backLabel={
                          backIndex === "namespace"
                            ? `Back to ${namespaceSettingsLabel}`
                            : "Back to Settings"
                        }
                        onBack={() => {
                          if (document.activeElement instanceof HTMLElement)
                            origin.current = document.activeElement;
                          setIndex(backIndex);
                        }}
                      />
                    </>
                  ) : (
                    page
                  )}
                </SettingsLayout>
              )}
              {compact && !inlineIndex && (
                <SettingsSheet
                  title="Me"
                  open={index === "me"}
                  onOpenChange={(open) => {
                    if (!open) setIndex(null);
                  }}
                  finalFocus={() => origin.current}
                >
                  <UserMenuMe
                    name={viewer.name}
                    initials={viewer.initial}
                    email={viewer.email}
                    username={viewer.username}
                    labels={meLabels}
                    settingsIndex={{
                      current: unavailable ? undefined : screen,
                      profileLabel: "Profile",
                      profileHref: personal.profile ?? "",
                      appearanceHref: personal.appearance,
                      showComputerOnly:
                        allowedRoute("settings_tokens") &&
                        allowedRoute("settings_profile") &&
                        isReleased("account_deletion", released),
                      entries: inNamespace
                        ? undefined
                        : settingsNavItems?.map(({ id, label, href }) => ({
                            id: `host:${id}`,
                            label,
                            href,
                          })),
                      onNavigate: follow,
                    }}
                    summaries={{ notifications: phoneNotificationsSummary }}
                    actions={{
                      agents: { href: personal.agents },
                      notifications: { href: personal.notifications },
                      sessions: { href: personal.sessions },
                      help: {
                        onSelect: () => {
                          setIndex(null);
                          openHelp();
                        },
                      },
                      signOut: { onSelect: onSignOut },
                    }}
                  />
                </SettingsSheet>
              )}
            </>
          );
        }}
      </AppFrame>
    </div>
  );
}
