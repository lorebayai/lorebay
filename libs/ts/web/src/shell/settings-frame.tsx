"use client";

import { useTranslations } from "#translator";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  SettingsLayout,
  SettingsOrganizationIndex,
  type SettingsIndexSection,
} from "@lorebay/ui/settings-layout";
import {
  namespaceSettingsSections,
  SettingsNav,
  type SettingsNavAccount,
  type SettingsNavExternal,
  type SettingsNavSection,
} from "@lorebay/ui/settings-nav";
import { ArrowLeft, SlidersHorizontal } from "lucide-react";
import {
  createContext,
  useCallback,
  useContext,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { createPortal, flushSync } from "react-dom";
import { routes, type RouteId } from "../routes";
import type { NavEntry } from "../slots";
import {
  AppFrame,
  FrameWebBase,
  type AppFrameProps,
  type FramePersonalLinks,
} from "./app-frame";
import {
  clearMeHistoryFlag,
  developerExternals,
  hasOpenMeSession,
  MeSheet,
  meOrgSection,
  popMeHistoryState,
  pushMeHistoryState,
  resolvePersonalLinks,
  useMeSheetHistory,
} from "./me-sheet";
import {
  basedRouteHref,
  isPlainLinkClick,
  routeIsVisible,
  namespacedHref,
} from "./route-navigation";
import { usePageRoutes } from "./page-routes";
import { FrameContext } from "./frame-context";
import { FrameOfflineNotice } from "./frame-offline-notice";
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

function startSettingsViewTransition(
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

export const settingsCompactViewport =
  "(width <= 640px), (width < 1024px) and (height <= 500px), (width <= 1024px) and (height <= 480px)";

export type SettingsFrameProps = SettingsFrameData & {
  screen?: SettingsScreen;
  composition?: "shell" | "organization";
  title: string;
  width?: "narrow" | "list" | "sheet";
  count?: number;
  description?: ReactNode;
  headerAction?: ReactNode | ((viewport: { compact: boolean }) => ReactNode);
  hideHeading?: boolean;
  unavailable?: boolean;
  initialIndex?: SettingsIndex;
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

const namespaceSections = [
  { id: "members", route: "members" },
  { id: "audit-log", route: "audit_log" },
  { id: "agents", route: "agent_registry" },
] as const satisfies readonly { id: SettingsNavSection; route: RouteId }[];

export const SettingsAddressVisit = createContext(false);

type SettingsHeaderActionSlot = {
  host: HTMLSpanElement | null;
  mount: () => () => void;
};
const SettingsHeaderActionContext =
  createContext<SettingsHeaderActionSlot | null>(null);

export function SettingsHeaderAction({ children }: { children: ReactNode }) {
  const slot = useContext(SettingsHeaderActionContext);
  useLayoutEffect(() => (slot ? slot.mount() : undefined), [slot]);
  return slot?.host ? createPortal(children, slot.host) : null;
}

export function SettingsFrame({
  screen,
  composition = "shell",
  title,
  count,
  description,
  settingsNamespace,
  personalLinks,
  headerAction,
  width,
  hideHeading,
  unavailable = false,
  initialIndex,
  phoneIndex,
  onPhoneIndexChange,
  pluginCommandsHref,
  children,
  ...frame
}: SettingsFrameProps) {
  const t = useTranslations();
  const webBase = useContext(FrameWebBase);
  const pageRoutes = usePageRoutes();
  const controller = useContext(FrameContext);
  const frameRoot = useRef<HTMLDivElement>(null);
  const origin = useRef<HTMLElement | null>(null);
  const skipMeFocus = useRef(false);
  const [headerActionHost, setHeaderActionHost] =
    useState<HTMLSpanElement | null>(null);
  const [headerActionCount, setHeaderActionCount] = useState(0);
  const mountHeaderAction = useCallback(() => {
    setHeaderActionCount((current) => current + 1);
    return () => {
      setHeaderActionCount((current) => Math.max(0, current - 1));
    };
  }, []);
  const headerActionSlot = useMemo<SettingsHeaderActionSlot>(
    () => ({ host: headerActionHost, mount: mountHeaderAction }),
    [headerActionHost, mountHeaderAction],
  );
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
  const navigation = {
    released,
    restrictedTo,
    multipleLanguages: frame.multipleLanguages,
    namespace: namespace.slug,
    namespaceId: namespace.id,
  };
  const activeNamespace = currentSettingsNamespace({
    namespace,
    settingsNamespace,
  });
  const inNamespace =
    composition === "organization" ||
    namespaceSections.some(({ id }) => id === screen);
  const namespaceSettingsLabel = t("web.shell.frame.namespaceSettings", {
    name: namespace.name,
  });
  const namespaceScope = namespace.id;
  const [visit, setVisit] = useState<{
    index: SettingsIndex | null;
    scope: string;
  }>(() => ({
    index:
      initialIndex ??
      (phoneIndex === undefined && hasOpenMeSession() ? "me" : null),
    scope: namespaceScope,
  }));
  if (visit.scope !== namespaceScope) {
    setVisit({
      index: visit.index === "me" ? "me" : null,
      scope: namespaceScope,
    });
  }
  const index = phoneIndex === undefined ? visit.index : phoneIndex;
  // The phone settings index replaces the page, so a page's footer must not show over it.
  const phoneWorkspaceFooter =
    index === null ? frame.phoneWorkspaceFooter : undefined;
  const routeKey =
    controller?.path ??
    (typeof window !== "undefined" ? window.location.pathname : undefined);
  useMeSheetHistory(
    phoneIndex === undefined,
    (shouldOpen) => {
      if (shouldOpen) skipMeFocus.current = false;
      setVisit((current) => {
        if (shouldOpen) return { index: "me", scope: namespaceScope };
        return current.index === "me"
          ? { index: null, scope: namespaceScope }
          : current;
      });
    },
    routeKey,
  );
  const allowedRoute = (id: RouteId) => routeIsVisible(navigation, id);
  const personal = resolvePersonalLinks(webBase, navigation, personalLinks);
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
  const externals: SettingsNavExternal[] = inNamespace
    ? []
    : developerExternals({ released, restrictedTo }, pluginCommandsHref);
  const account: SettingsNavAccount = inNamespace
    ? {
        kind: "namespace",
        name: namespace.name,
        initial: namespace.initial,
        caption: t("web.shell.settingsFrame.org"),
      }
    : { kind: "person", name: viewer.name, initial: viewer.initial };

  function setIndex(next: SettingsIndex | null) {
    if (phoneIndex === undefined)
      setVisit({ index: next, scope: namespaceScope });
    onPhoneIndexChange?.(next);
  }

  function openIndex(next: SettingsIndex, invoker: HTMLElement) {
    skipMeFocus.current = false;
    origin.current = invoker;
    if (next === "me" && phoneIndex === undefined) {
      pushMeHistoryState();
    }
    setIndex(next);
  }

  function follow(event: MouseEvent, href: string) {
    if (!isPlainLinkClick(event)) return;
    event.preventDefault();
    skipMeFocus.current = true;
    clearMeHistoryFlag();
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
    startSettingsViewTransition(event, direction, update);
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
      const section = namespaceSettingsSections(t).find(
        (core) => core.id === id,
      );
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
        href: namespacedHref(webBase, href, namespace.slug, pageRoutes),
      });
  const canOpenNamespace =
    !unavailable &&
    allowedRoute("namespace_settings") &&
    activeNamespace?.permissions.has("read_tenant") &&
    indexSections.length > 0;
  return (
    <div ref={frameRoot} className={styles.frame}>
      <AppFrame
        {...frame}
        phoneWorkspaceFooter={phoneWorkspaceFooter}
        hidePhoneWorkspaceFooter={index !== null}
        area="settings"
        title={unavailable ? undefined : t("web.shell.pageNames.settings")}
        hideDesktopHeader
        phonePage={unavailable && index !== "me" ? undefined : "full"}
        phoneMeOpen={index === "me"}
        settingsNamespace={activeNamespace}
        scrollPhoneWorkspace
        scrollDesktopNavigation
        accountLinks={{ personal }}
        settingsNavigation={{
          sidebar: unavailable || !hasSidebar ? undefined : settingsNav(),
          current: unavailable ? false : "me",
          onOpenMe: (invoker) => {
            openIndex("me", invoker);
          },
          onCloseMe: () => {
            skipMeFocus.current = true;
            clearMeHistoryFlag();
            setIndex(null);
          },
        }}
      >
        {({ compact, openHelp }) => {
          const inlineIndex =
            compact && index === "namespace" && canOpenNamespace;
          const inlineMe = compact && index === "me";
          const backIndex =
            inNamespace && canOpenNamespace ? "namespace" : "me";
          const meOrg = meOrgSection({
            webBase,
            namespace,
            settingsNamespace: activeNamespace,
            navigation: {
              released,
              restrictedTo,
              namespace: namespace.slug,
              namespaceId: namespace.id,
            },
            membersLabel: t("web.shell.pageNames.members"),
          });
          const page =
            typeof children === "function" ? children({ compact }) : children;
          return (
            <SettingsHeaderActionContext.Provider value={headerActionSlot}>
              <div className={styles.pageHost} hidden={inlineMe}>
                {controller?.pageBanner}
                {unavailable ? (
                  page
                ) : (
                  <SettingsLayout
                    composition={inlineIndex ? "shell" : composition}
                    width={inlineIndex ? undefined : width}
                    compact={compact}
                    title={
                      inlineIndex ? t("web.shell.pageNames.settings") : title
                    }
                    count={inlineIndex ? undefined : count}
                    description={inlineIndex ? undefined : description}
                    headerAction={
                      !inlineIndex ? (
                        headerAction !== undefined ? (
                          typeof headerAction === "function" ? (
                            headerAction({ compact })
                          ) : (
                            headerAction
                          )
                        ) : headerActionCount > 0 ? (
                          <span ref={setHeaderActionHost} />
                        ) : undefined
                      ) : undefined
                    }
                    hideHeading={!inlineIndex && hideHeading}
                    back={
                      compact &&
                      !inlineIndex && (
                        <IconButton
                          className={styles.back}
                          data-settings-back=""
                          label={t("web.shell.apiReference.back")}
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
                      <>
                        <FrameOfflineNotice />
                        <SettingsOrganizationIndex
                          label={namespaceSettingsLabel}
                          current={screen}
                          sections={indexSections}
                          requests={
                            personal.inbox
                              ? { href: personal.inbox, count: counts.waiting }
                              : undefined
                          }
                          onFollow={follow}
                        />
                      </>
                    ) : (
                      page
                    )}
                  </SettingsLayout>
                )}
              </div>
              {inlineMe && (
                <MeSheet
                  open
                  fetchSummaries={Boolean(controller)}
                  base={webBase}
                  viewer={viewer}
                  released={released}
                  restrictedTo={restrictedTo}
                  pluginCommandsHref={pluginCommandsHref}
                  personalLinks={personal}
                  personalSettingsNavItems={
                    inNamespace
                      ? frame.personalSettingsNavItems
                      : (frame.personalSettingsNavItems ?? settingsNavItems)
                  }
                  namespace={namespace.slug}
                  namespaceId={namespace.id}
                  orgHeading={meOrg.orgHeading}
                  orgRows={meOrg.orgRows}
                  current={unavailable || inNamespace ? undefined : screen}
                  summaries={
                    phoneNotificationsSummary
                      ? { notifications: phoneNotificationsSummary }
                      : undefined
                  }
                  helpEmail={frame.helpEmail}
                  onNavigate={follow}
                  onHelp={() => {
                    skipMeFocus.current = true;
                    if (phoneIndex === undefined) {
                      popMeHistoryState();
                    }
                    setIndex(null);
                    openHelp();
                  }}
                  onSignOut={() => {
                    skipMeFocus.current = true;
                    clearMeHistoryFlag();
                    setIndex(null);
                    onSignOut();
                  }}
                />
              )}
            </SettingsHeaderActionContext.Provider>
          );
        }}
      </AppFrame>
    </div>
  );
}
