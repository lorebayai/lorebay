"use client";

import { useLocale, useTranslations } from "#translator";
import { formats } from "@lorebay/ui/format";
import { useEffect, useRef, useState, type MouseEvent } from "react";
import { z } from "zod";
import { UserMenuMe, type UserMenuMeLabels } from "@lorebay/ui/user-menu";

import { isReleased } from "../capabilities";
import { routes, type RouteId } from "../routes";
import type { NavEntry } from "../slots";
import type { SettingsNavExternal } from "@lorebay/ui/settings-nav";
import type { FramePersonalLinks } from "./app-frame";
import {
  allowedRouteHref,
  basedRouteHref,
  namespacedHref,
  routeIsVisible,
} from "./route-navigation";
import { usePageRoutes } from "./page-routes";
import styles from "./me-sheet.module.css";

const notificationSettingsSchema = z.object({
  waiting_on_you: z.enum(["on", "off"]),
  digest: z.object({
    frequency: z.enum(["daily", "weekly", "off"]),
    hour: z.string().regex(/^(?:[01][0-9]|2[0-3]):00$/),
    skip_quiet_days: z.enum(["on", "off"]),
    time_zone: z.string(),
  }),
  always_sent: z.string().optional(),
});

const meTabDataSchema = z.object({
  name: z.string().optional(),
  notificationSettings: notificationSettingsSchema.optional(),
  summaries: z
    .object({
      notifications: z.string().optional(),
      sessions: z.string().optional(),
      sessionCount: z.number().int().nonnegative().optional(),
      agentsWaitingCount: z.number().int().nonnegative().optional(),
    })
    .optional(),
});

export type MeTabData = z.output<typeof meTabDataSchema>;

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

export function resolvePersonalLinks(
  webBase: string,
  navigation: {
    released: ReadonlySet<string>;
    multipleLanguages?: boolean;
    restrictedTo?: readonly string[] | null;
    namespace?: string;
    namespaceId?: string;
  },
  suppliedLinks: Partial<FramePersonalLinks> = {},
): Partial<FramePersonalLinks> {
  const personal: Partial<FramePersonalLinks> = {};
  for (const link of Object.keys(
    personalRoutes,
  ) as (keyof FramePersonalLinks)[]) {
    const route = personalRoutes[link];
    if (!routes[route].built) continue;
    const supplied =
      suppliedLinks[link] ??
      (link === "sessions" ? suppliedLinks.security : undefined);
    const resolvedHref = basedRouteHref(webBase, route);
    const defaultHref =
      link === "sessions" && resolvedHref
        ? `${resolvedHref}#sessions`
        : resolvedHref;
    const href = allowedRouteHref(
      webBase,
      navigation,
      supplied ?? defaultHref,
      route,
    );
    if (href) personal[link] = href;
  }
  return personal;
}

export function developerExternals(
  navigation: {
    released: ReadonlySet<string>;
    restrictedTo?: readonly string[] | null;
  },
  pluginCommandsHref?: string,
): SettingsNavExternal[] {
  const externals: SettingsNavExternal[] = [];
  if (routeIsVisible(navigation, "api_reference"))
    externals.push("api-reference");
  if (
    navigation.restrictedTo == null &&
    pluginCommandsHref &&
    isReleased("profile", navigation.released)
  )
    externals.push("plugin-commands");
  return externals;
}

const ME_STATE_KEY = "__lorebayMeSheet";

function isStateRecord(state: unknown): state is Record<string, unknown> {
  return typeof state === "object" && state !== null;
}

function hasMeState(state: unknown): boolean {
  return isStateRecord(state) && state[ME_STATE_KEY] === true;
}

let historyInitialized = false;
let popBackToMePending = false;
let pendingProgrammaticPops = 0;
let repushOnPop = false;
let activeMeHref: string | null = null;
let activePopSubscriber: {
  path: () => string;
  onChange: (open: boolean) => void;
} | null = null;

function currentLocationKey(): string {
  return `${window.location.pathname}${window.location.search}`;
}

function writeMeHistoryState() {
  const nextState = isStateRecord(window.history.state)
    ? { ...window.history.state, [ME_STATE_KEY]: true }
    : { [ME_STATE_KEY]: true };
  window.history.pushState(nextState, "", window.location.href);
}

function ensureMeHistoryListener() {
  if (typeof window === "undefined" || historyInitialized) return;
  historyInitialized = true;
  const navEntry = performance.getEntriesByType("navigation")[0] as
    PerformanceNavigationTiming | undefined;
  if (navEntry?.type === "back_forward" && hasMeState(window.history.state)) {
    popBackToMePending = true;
  } else if (hasMeState(window.history.state)) {
    const stateRecord = isStateRecord(window.history.state)
      ? window.history.state
      : {};
    const cleaned = Object.fromEntries(
      Object.entries(stateRecord).filter(([key]) => key !== ME_STATE_KEY),
    );
    window.history.replaceState(cleaned, "", window.location.href);
  }
  window.addEventListener("popstate", (event) => {
    if (pendingProgrammaticPops > 0) {
      pendingProgrammaticPops -= 1;
      if (repushOnPop) {
        repushOnPop = false;
        if (!hasMeState(window.history.state)) {
          writeMeHistoryState();
        }
        activeMeHref = currentLocationKey();
      }
      return;
    }
    repushOnPop = false;
    const isMeEntry = hasMeState(event.state);
    activeMeHref = isMeEntry ? currentLocationKey() : null;
    if (
      activePopSubscriber &&
      activePopSubscriber.path() === window.location.pathname
    ) {
      popBackToMePending = false;
      activePopSubscriber.onChange(isMeEntry);
    } else {
      popBackToMePending = isMeEntry;
    }
  });
}

function consumePendingMePop(): boolean {
  if (typeof window === "undefined") return false;
  ensureMeHistoryListener();
  if (popBackToMePending && hasMeState(window.history.state)) {
    popBackToMePending = false;
    activeMeHref = currentLocationKey();
    return true;
  }
  popBackToMePending = false;
  return false;
}

/** Whether a Me sheet pushed in this SPA session should stay open across same-route Suspense remounts. */
export function hasOpenMeSession(): boolean {
  if (typeof window === "undefined" || !historyInitialized) return false;
  if (pendingProgrammaticPops > 0 && !repushOnPop) return false;
  return (
    activeMeHref === currentLocationKey() &&
    (repushOnPop || hasMeState(window.history.state))
  );
}

export function pushMeHistoryState() {
  if (typeof window === "undefined") return;
  ensureMeHistoryListener();
  popBackToMePending = false;
  activeMeHref = currentLocationKey();
  if (pendingProgrammaticPops > 0) {
    repushOnPop = true;
    return;
  }
  if (hasMeState(window.history.state)) return;
  writeMeHistoryState();
}

export function popMeHistoryState() {
  if (typeof window === "undefined") return;
  popBackToMePending = false;
  repushOnPop = false;
  activeMeHref = null;
  if (pendingProgrammaticPops > 0) return;
  if (hasMeState(window.history.state)) {
    pendingProgrammaticPops += 1;
    window.history.back();
  }
}

export function clearMeHistoryFlag() {
  popBackToMePending = false;
  repushOnPop = false;
  activeMeHref = null;
}

export function useMeSheetHistory(
  enabled: boolean,
  onStateChange: (open: boolean) => void,
  routeKey?: string,
) {
  const onStateChangeRef = useRef(onStateChange);
  const renderedPathRef = useRef("");
  const prevRouteKeyRef = useRef(routeKey);
  useEffect(() => {
    onStateChangeRef.current = onStateChange;
  }, [onStateChange]);

  useEffect(() => {
    if (!enabled) {
      prevRouteKeyRef.current = routeKey;
      return;
    }
    const routeChanged = prevRouteKeyRef.current !== routeKey;
    prevRouteKeyRef.current = routeKey;
    renderedPathRef.current = window.location.pathname;
    ensureMeHistoryListener();
    let cancelled = false;
    if (consumePendingMePop()) {
      queueMicrotask(() => {
        if (!cancelled) onStateChangeRef.current(true);
      });
    } else if (
      routeChanged &&
      !hasMeState(window.history.state) &&
      !(pendingProgrammaticPops > 0 && repushOnPop)
    ) {
      clearMeHistoryFlag();
      queueMicrotask(() => {
        if (!cancelled) onStateChangeRef.current(false);
      });
    }
    const subscriber = {
      path: () => renderedPathRef.current,
      onChange: (shouldOpen: boolean) => {
        onStateChangeRef.current(shouldOpen);
      },
    };
    activePopSubscriber = subscriber;
    return () => {
      cancelled = true;
      if (activePopSubscriber === subscriber) {
        activePopSubscriber = null;
      }
    };
  }, [enabled, routeKey]);
}

const graphemeSegmenter = new Intl.Segmenter(undefined, {
  granularity: "grapheme",
});

function avatarInitials(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return "";
  const firstGrapheme = (word: string) =>
    graphemeSegmenter.segment(word)[Symbol.iterator]().next().value?.segment ??
    "";
  if (!/^[\p{Script=Latin}\p{Mark}\s'’-]+$/u.test(trimmed)) {
    return firstGrapheme(trimmed).toUpperCase();
  }
  return trimmed
    .split(/\s+/u)
    .filter(Boolean)
    .slice(0, 2)
    .map(firstGrapheme)
    .join("")
    .toUpperCase();
}

export function meOrgSection({
  webBase,
  namespace,
  settingsNamespace,
  navigation,
  membersLabel,
}: {
  webBase: string;
  namespace: { id: string; slug?: string; name: string };
  settingsNamespace?: {
    slug?: string;
    kind: string;
    permissions: ReadonlySet<string>;
  };
  navigation: {
    released: ReadonlySet<string>;
    restrictedTo?: readonly string[] | null;
    namespace?: string;
    namespaceId: string;
  };
  membersLabel: string;
}): {
  orgHeading?: string;
  orgRows?: { id: string; label: string; href: string }[];
} {
  const slug = settingsNamespace?.slug ?? namespace.slug;
  if (
    !slug ||
    settingsNamespace?.kind !== "org" ||
    !settingsNamespace.permissions.has("read_tenant") ||
    !routeIsVisible(navigation, "members")
  ) {
    return {};
  }
  const href = basedRouteHref(webBase, "members", {
    namespace: slug,
  });
  if (!href) return {};
  return {
    orgHeading: namespace.name,
    orgRows: [{ id: "members", label: membersLabel, href }],
  };
}

export function MeSheet({
  open,
  fetchSummaries = true,
  base,
  viewer,
  released,
  restrictedTo,
  pluginCommandsHref,
  personalLinks,
  personalSettingsNavItems,
  namespace,
  namespaceId,
  orgHeading,
  orgRows,
  current,
  summaries,
  helpEmail,
  onNavigate,
  onHelp,
  onSignOut,
}: {
  open: boolean;
  fetchSummaries?: boolean;
  base: string;
  viewer: {
    name: string;
    initial: string;
    email: string;
    username?: string;
  };
  released: ReadonlySet<string>;
  restrictedTo?: readonly string[] | null;
  pluginCommandsHref?: string;
  personalLinks: Partial<FramePersonalLinks>;
  personalSettingsNavItems?: readonly NavEntry[];
  namespace?: string;
  namespaceId?: string;
  orgHeading?: string;
  orgRows?: readonly { id: string; label: string; href: string }[];
  current?: string;
  summaries?: Partial<Record<"agents" | "notifications" | "sessions", string>>;
  helpEmail?: string;
  onNavigate: (event: MouseEvent, href: string) => void;
  onHelp: () => void;
  onSignOut: () => void;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const pageRoutes = usePageRoutes();
  const themes = {
    light: t("web.shell.account.themeLight"),
    dark: t("web.shell.account.themeDark"),
    system: t("web.shell.account.themeSystem"),
  };
  const meLabels: UserMenuMeLabels = {
    navigation: t("web.shell.meSheet.navigation"),
    agents: t("web.shell.pageNames.my_agents"),
    notifications: t("web.shell.pageNames.settings_notifications"),
    appearance: t("web.shell.pageNames.settings_appearance"),
    sessions: t("web.shell.pageNames.settings_security"),
    developer: t("web.shell.meSheet.developer"),
    help: t("web.shell.meSheet.help"),
    signOut: t("web.shell.account.signOut"),
    themes,
    themeChoices: themes,
  };
  const [live, setLive] = useState<MeTabData>();
  const [prevOpen, setPrevOpen] = useState(open);
  const cycleRef = useRef(0);

  if (prevOpen !== open) {
    setPrevOpen(open);
    if (!open && live !== undefined) {
      setLive(undefined);
    }
  }

  useEffect(() => {
    if (!open || !fetchSummaries || !isReleased("me_tab", released)) return;
    const cycle = ++cycleRef.current;
    const controller = new AbortController();
    const basePath = `${base.replace(/\/+$/u, "")}/web/me-tab`;
    const url = namespaceId
      ? `${basePath}?namespace=${encodeURIComponent(namespaceId)}`
      : basePath;

    void fetch(url, {
      credentials: "same-origin",
      signal: controller.signal,
    })
      .then(async (response) => {
        if (!response.ok || cycleRef.current !== cycle) return;
        const body: unknown = await response.json();
        const parsed = meTabDataSchema.safeParse(body);
        if (parsed.success && cycleRef.current === cycle) {
          setLive(parsed.data);
        }
      })
      .catch(() => {
        // Links remain usable even when live summaries cannot load.
      });

    return () => {
      controller.abort();
      cycleRef.current += 1;
    };
  }, [base, fetchSummaries, namespaceId, open, released]);

  const activeLive = open ? live : undefined;
  const displayName = activeLive?.name ?? viewer.name;
  const liveInitials = activeLive?.name ? avatarInitials(activeLive.name) : "";
  const initials = liveInitials || viewer.initial;
  const externals = developerExternals(
    { released, restrictedTo },
    pluginCommandsHref,
  );
  const apiReferenceHref = externals.includes("api-reference")
    ? basedRouteHref(base, "api_reference")
    : undefined;
  const developer: {
    id: string;
    label: string;
    href: string;
    external?: boolean;
  }[] = [];
  if (personalLinks.tokens)
    developer.push({
      id: "tokens",
      label: t("web.shell.pageNames.settings_tokens"),
      href: personalLinks.tokens,
    });
  if (personalLinks.webhooks)
    developer.push({
      id: "webhooks",
      label: t("web.shell.pageNames.settings_webhooks"),
      href: personalLinks.webhooks,
    });
  if (externals.includes("plugin-commands") && pluginCommandsHref)
    developer.push({
      id: "plugin-commands",
      label: t("web.shell.meSheet.pluginCommands"),
      href: pluginCommandsHref,
      external: true,
    });

  // A phone's Help lists no keys, so it can be left with nothing to show.
  const helpHasContent =
    helpEmail !== undefined ||
    apiReferenceHref !== undefined ||
    isReleased("single_key_shortcuts", released);
  const sessionsSummary = personalLinks.sessions
    ? activeLive?.summaries?.sessionCount !== undefined
      ? t("web.shell.meSheet.activeBrowsers", {
          count: activeLive.summaries.sessionCount,
        })
      : (activeLive?.summaries?.sessions ?? summaries?.sessions)
    : undefined;
  const notificationsSummary = personalLinks.notifications
    ? activeLive?.notificationSettings
      ? t("web.shell.meSheet.notificationSummary", {
          requestEnabled: String(
            activeLive.notificationSettings.waiting_on_you === "on",
          ),
          digestFrequency: activeLive.notificationSettings.digest.frequency,
          time: formats(locale, "UTC").clockTime(
            activeLive.notificationSettings.digest.hour,
          ),
        })
      : (activeLive?.summaries?.notifications ?? summaries?.notifications)
    : undefined;
  const agentsWaitingCount = activeLive?.summaries?.agentsWaitingCount;
  const agentsSummary = personalLinks.agents
    ? agentsWaitingCount !== undefined
      ? agentsWaitingCount > 0
        ? t("web.shell.meSheet.agentsWaiting", { count: agentsWaitingCount })
        : undefined
      : summaries?.agents
    : undefined;
  const entries = (personalSettingsNavItems ?? []).map(
    ({ id, label, href }) => ({
      id: `host:${id}`,
      label,
      href: namespacedHref(base, href, namespace, pageRoutes),
    }),
  );

  if (!open) return null;

  return (
    <div className={styles.page} data-phone-header="">
      <UserMenuMe
        name={displayName}
        initials={initials}
        email={viewer.email}
        username={viewer.username}
        labels={meLabels}
        settingsIndex={{
          current,
          profileLabel: t("web.shell.pageNames.settings_profile"),
          profileHref: personalLinks.profile ?? "",
          appearanceHref: personalLinks.appearance,
          orgHeading,
          orgRows: orgRows && orgRows.length > 0 ? orgRows : undefined,
          entries: entries.length > 0 ? entries : undefined,
          developer: developer.length > 0 ? developer : undefined,
          onNavigate,
        }}
        summaries={{
          agents: agentsSummary,
          sessions: sessionsSummary,
          notifications: notificationsSummary,
        }}
        actions={{
          agents: { href: personalLinks.agents },
          notifications: { href: personalLinks.notifications },
          sessions: { href: personalLinks.sessions },
          help: helpHasContent ? { onSelect: onHelp } : undefined,
          signOut: { onSelect: onSignOut },
        }}
      />
    </div>
  );
}
