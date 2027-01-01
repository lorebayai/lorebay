"use client";

import { personFirstName } from "@lorebay/ui/person-initials";
import { AgentNoticeShellContext, FrameContext } from "./frame-context";

import {
  AppShell,
  AppShellScopeSwitcher,
  AppShellSections,
  type AppShellItem,
  type AppShellScope,
  type AppShellLayout,
} from "@lorebay/ui/app-shell";
import { Breadcrumb } from "@lorebay/ui/breadcrumb";
import { Button } from "@lorebay/ui/button";
import {
  CommandPalette,
  type CommandPaletteGroup,
  type CommandPaletteItem,
  type CommandPaletteProps,
} from "@lorebay/ui/command-palette";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { Sidebar } from "@lorebay/ui/sidebar";
import { SidebarItem } from "@lorebay/ui/sidebar-item";
import { SpaceMenu, SpaceMenuFoot } from "@lorebay/ui/space-menu";
import { Tile } from "@lorebay/ui/tile";
import {
  UserMenu,
  type UserMenuLabels,
  type UserMenuTheme,
} from "@lorebay/ui/user-menu";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import {
  ArrowLeft,
  Blocks,
  BookOpen,
  Bot,
  ChevronDown,
  Coins,
  Flag,
  Folder,
  House,
  Inbox,
  Layers,
  LayoutDashboard,
  ListChecks,
  Newspaper,
  Search,
  Settings,
  Tag,
  Target,
  User,
  Users,
  Wrench,
} from "lucide-react";
import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  useSyncExternalStore,
  type MouseEvent,
  type ReactNode,
} from "react";
import { createPortal } from "react-dom";
import { useTranslations } from "#translator";
import type { Translate } from "@lorebay/ui/messages";
import type { Surface } from "../api/discovery";
import { isReleased } from "../capabilities";
import { routePath, routes, type PageRoutes, type RouteId } from "../routes";
import type { PageNavItem } from "../routes/page-navigation";
import { filled, type NavEntry } from "../slots";
import { AccountMenuItems } from "./account-menu-items";
import css from "./app-frame.module.css";
import { ArrangeSpaces } from "./arrange-spaces";
import { FrameShortcuts } from "./frame-shortcuts";
import {
  clearMeHistoryFlag,
  MeSheet,
  meOrgSection,
  popMeHistoryState,
  pushMeHistoryState,
  resolvePersonalLinks,
  useMeSheetHistory,
} from "./me-sheet";
import { personOrgParts } from "./namespace-name";
import {
  basedRouteHref,
  isPlainLinkClick,
  namespacedHref,
  routeIsVisible,
} from "./route-navigation";
import {
  canReceiveFocus,
  findPageSearch,
  focusPageSearch,
  moveListFocus,
} from "./list-keys";
import { shortcuts } from "./shortcuts";

export type Area = "home" | "search" | "inbox" | "feed" | "spaces" | "agents";

export type SpaceSection =
  | "overview"
  | "goals"
  | "tasks"
  | "knowledge"
  | "files"
  | "feed"
  | "members"
  | "settings";

export interface FrameSpace {
  id: string;
  name: string;
  icon: string;
  tint: 1 | 2 | 3;
  href: string;
  waiting: number;
  changed: boolean;
  lead: boolean;
  closed?: boolean;
  peopleCount?: number;
  agentCount?: number;
  /** Pinned spaces lead the switcher; the array is the saved order. */
  pinned?: boolean;
}

export const FrameSpaceScope = createContext<FrameSpace | undefined>(undefined);
export const FrameWebBase = createContext("");
export const FrameSingleKeys = createContext(false);
export const FrameInboxKey = createContext<
  ((handler: ((key: string) => boolean) | undefined) => () => void) | undefined
>(undefined);

const FrameNamespaceMenuButton = createContext<
  (() => HTMLElement | null) | null
>(null);

/** Returns the visible namespace menu button, for a dialog's `finalFocus`. */
export function useNamespaceMenuButton(): () => HTMLElement | null {
  const getter = useContext(FrameNamespaceMenuButton);
  return useCallback(() => getter?.() ?? null, [getter]);
}

const FrameCompact = createContext(false);

/** Whether the surrounding `AppFrame` renders in compact layout (with a phone footer). */
export function useAppFrameCompact(): boolean {
  return useContext(FrameCompact);
}

type PhoneHeaderEndSlot = {
  host: HTMLDivElement | null;
};
const FramePhoneHeaderEnd = createContext<PhoneHeaderEndSlot | null>(null);

export function PhoneHeaderEnd({ children }: { children: ReactNode }) {
  const slot = useContext(FramePhoneHeaderEnd);
  if (!slot?.host) return null;
  return createPortal(children, slot.host);
}

type PhoneFooterSlot = {
  host: HTMLDivElement | null;
  mount: () => () => void;
  hidden?: boolean;
};

const FramePhoneFooter = createContext<PhoneFooterSlot | null>(null);

/** Whether a mounted `PhoneWorkspaceFooter` already has its footer slot in the layout. */
export function usePhoneWorkspaceFooterReady(): boolean {
  const slot = useContext(FramePhoneFooter);
  return !slot || Boolean(slot.hidden) || slot.host !== null;
}

export function PhoneWorkspaceFooter({ children }: { children: ReactNode }) {
  const slot = useContext(FramePhoneFooter);
  useLayoutEffect(() => (slot?.hidden ? undefined : slot?.mount()), [slot]);
  if (!slot) return <>{children}</>;
  if (slot.hidden) return null;
  return slot.host ? createPortal(children, slot.host) : null;
}

const FramePhoneActions = createContext<HTMLDivElement | null>(null);

export function PhoneWorkspaceAction({ children }: { children: ReactNode }) {
  const host = useContext(FramePhoneActions);
  return host ? createPortal(children, host) : <>{children}</>;
}

type PhoneHeaderActionsSlot = {
  host: HTMLSpanElement | null;
  mount: () => () => void;
};
const FramePhoneHeaderActions = createContext<PhoneHeaderActionsSlot | null>(
  null,
);

/** Portals page-level actions (such as List options) beside Search in the phone space top bar, falling back inline when the shell is non-compact (641–760 px). */
export function PhoneHeaderActions({ children }: { children: ReactNode }) {
  const slot = useContext(FramePhoneHeaderActions);
  const compact = useContext(FrameCompact);
  useLayoutEffect(
    () => (slot && compact ? slot.mount() : undefined),
    [slot, compact],
  );
  if (!slot || !compact) {
    return <div className={css.phoneHeaderActionsInline}>{children}</div>;
  }
  return slot.host ? createPortal(children, slot.host) : null;
}

export type FramePersonalLinks = {
  settings: string;
  profile: string;
  notifications: string;
  security: string;
  sessions: string;
  appearance: string;
  tokens: string;
  webhooks: string;
  home: string;
  feed: string;
  agents: string;
  inbox: string;
};

export interface AppFrameProps {
  released: ReadonlySet<string>;
  multipleLanguages?: boolean;
  restrictedTo?: readonly string[] | null;
  /** The host's entries after Core's areas on the rail and among the phone tabs. */
  navItems?: readonly NavEntry[];
  /** The host's personal settings entries, resolved outside any namespace. */
  personalSettingsNavItems?: readonly NavEntry[];
  pageNav?: readonly PageNavItem[];
  pageRoutes?: PageRoutes;
  spacePageHrefs?: Readonly<Record<string, string | undefined>>;
  filteredPageSearch?: boolean;
  /** Changes with the page shown; an open search closes then. */
  pageKey?: string;
  /** The end of the namespace menu, where a host puts its switcher. */
  namespaceMenuEnd?: ReactNode;
  /** Mounted outside the app frame's menus, for dialogs opened from a frame menu. */
  frameDialogs?: ReactNode;
  rail?: readonly Area[];
  namespace: {
    id: string;
    /** Named by the frame's links to pages whose path has no namespace. */
    slug?: string;
    name: string;
    /** The person whose own org this is; a short label cuts this name alone. */
    person?: string;
    initial: string;
    href: string;
    settingsHref?: string;
    logo?: string;
  };
  counts: {
    unread: number;
    /** Finished tasks whose result the reader hasn't opened. */
    newWork?: number;
    waiting: number;
    spaces: Readonly<Record<string, number>>;
  };
  viewer: {
    name: string;
    initial: string;
    email: string;
    username?: string;
  };
  area: Area | "settings" | "host";
  spaces: readonly FrameSpace[];
  spaceId?: string;
  section?: SpaceSection | null;
  breadcrumb?: {
    ancestors: readonly { label: string; href: string }[];
    prefix?: string;
    current: string;
  };
  title?: ReactNode;
  phoneHeaderEnd?: ReactNode;
  onInboxKey?: (key: string) => boolean;
  initialPanel?: "spaces" | "search" | "shortcuts" | "namespace";
  initialSearch?: string;
  singleKeyShortcuts: boolean;
  /** The server's address for help; without one there is no "Email us". */
  helpEmail?: string;
  /** The last change to the switch wasn't saved; the shortcuts list says so. */
  singleKeyShortcutsRefused?: boolean;
  onSingleKeyShortcutsChange?: (enabled: boolean) => void;
  spacePageLayout?: boolean;
  appearance?: {
    value: UserMenuTheme;
    onValueChange: (value: UserMenuTheme) => void;
  };
  phoneNotificationsSummary?: string;
  scrollPhoneWorkspace?: boolean;
  scrollDesktopNavigation?: boolean;
  hideDesktopHeader?: boolean;
  phoneWorkspaceFooter?: ReactNode;
  hidePhoneWorkspaceFooter?: boolean;
  phonePage?: "full";
  phoneMeOpen?: boolean;
  settingsNamespace?: {
    slug: string;
    kind: "org" | "personal";
    permissions: ReadonlySet<string>;
  };
  onInboxNavigate?: () => void;
  back?: { label: string; href: string };
  searchGroups?: readonly CommandPaletteGroup[];
  searchRecent?: CommandPaletteProps["recent"];
  onSearchOpenChange?: (open: boolean) => void;
  onSearchQuery?: CommandPaletteProps["onQueryChange"];
  searchFound?: CommandPaletteProps["found"];
  searchPending?: boolean;
  /** The records could not be searched. */
  searchFailed?: boolean;
  onSearchRetry?: () => void;
  sectionSearch?: CommandPaletteProps["sectionSearch"];
  onSearchSelect?: (item: CommandPaletteItem) => void;
  /** Absent when the viewer may not create a space. */
  onCreateSpace?: () => void;
  createSpaceDisabled?: boolean;
  /** Shows the space menu's count row, with both counts on the space. */
  onOpenSpaceJoinPrompt?: (spaceId: string) => void;
  onLeaveSpace?: (spaceId: string) => void;
  /** Adds Arrange spaces to the switcher; called once on Save. */
  onSpaceOrderChange?: (
    spaces: readonly { id: string; pinned: boolean }[],
  ) => void;
  onNavigate: (href: string) => void;
  /** The page is a Host's, whose own links move without asking the frame. */
  hostPage?: boolean;
  onSignOut: () => void;
  accountLinks?: {
    personal: Partial<FramePersonalLinks>;
  };
  settingsNavigation?: {
    sidebar: ReactNode;
    current?: "me" | false;
    onOpenMe: (origin: HTMLElement) => void;
    onCloseMe?: () => void;
  };
  children:
    | ReactNode
    | ((viewport: AppShellLayout & { openHelp: () => void }) => ReactNode);
}

const areaRoutes = {
  home: "home",
  inbox: "inbox",
  feed: "feed",
  agents: "my_agents",
} as const satisfies Partial<Record<Area, RouteId>>;

const defaultRail: readonly Area[] = [
  "home",
  "search",
  "inbox",
  "feed",
  "spaces",
  "agents",
];

const areaItems: Record<
  Area,
  { labelKey: Parameters<Translate>[0]; icon: typeof House }
> = {
  home: { labelKey: "web.shell.pageNames.home", icon: House },
  search: { labelKey: "web.shell.frame.search", icon: Search },
  inbox: { labelKey: "web.shell.pageNames.inbox", icon: Inbox },
  feed: { labelKey: "web.shell.pageNames.feed", icon: Newspaper },
  spaces: { labelKey: "web.shell.pageTitles.spaces", icon: Layers },
  agents: { labelKey: "web.shell.pageNames.agent_registry", icon: Bot },
};

const alwaysOnShortcuts = new Set(["search", "open-item", "files", "close"]);

export function spaceSectionAddress(href: string, route: RouteId) {
  const scope = /\/([^/?#]+)\/([^/?#]+)\/?$/u.exec(href);
  const namespace = scope?.[1];
  const space = scope?.[2];
  if (!scope || !namespace || !space) return href;
  return (
    href.slice(0, scope.index) +
    routePath(route, {
      namespace: decodeURIComponent(namespace),
      space: decodeURIComponent(space),
    })
  );
}

export function spaceActivityAddress(href: string) {
  return spaceSectionAddress(href, "space_feed");
}

const sections: readonly {
  id: SpaceSection;
  labelKey: Parameters<Translate>[0];
  icon: typeof House;
  route: RouteId;
  surface?: Surface;
  lead?: boolean;
}[] = [
  {
    id: "overview",
    labelKey: "web.shell.frame.overview",
    icon: LayoutDashboard,
    route: "space",
    surface: "overview",
  },
  {
    id: "goals",
    labelKey: "web.shell.pageNames.goals",
    icon: Target,
    route: "goals",
  },
  {
    id: "tasks",
    labelKey: "web.shell.pageNames.tasks",
    icon: ListChecks,
    route: "tasks",
  },
  {
    id: "knowledge",
    labelKey: "web.shell.pageNames.knowledge",
    icon: BookOpen,
    route: "knowledge",
  },
  {
    id: "files",
    labelKey: "web.shell.pageNames.files",
    icon: Folder,
    route: "files",
  },
  {
    id: "feed",
    labelKey: "web.shell.pageNames.space_feed",
    icon: Newspaper,
    route: "space_feed",
  },
  {
    id: "members",
    labelKey: "web.shell.pageNames.members",
    icon: Users,
    route: "space_members",
  },
  {
    id: "settings",
    labelKey: "web.shell.pageNames.settings",
    icon: Settings,
    route: "space_settings",
    lead: true,
  },
];

function sectionsFor(
  space: FrameSpace,
  released: ReadonlySet<string>,
  restrictedTo?: readonly string[] | null,
) {
  return sections.filter(
    ({ route, surface, lead }) =>
      routes[route].nav === "spaces" &&
      routeIsVisible({ released, restrictedTo }, route) &&
      (surface === undefined || isReleased(surface, released)) &&
      (!lead || space.lead),
  );
}

const spaceIcons = new Map([
  ["coins", Coins],
  ["flag", Flag],
  ["tag", Tag],
  ["wrench", Wrench],
]);

const spaceTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const shortName = personFirstName;

function isPlainClick(event: MouseEvent) {
  return (
    !event.defaultPrevented &&
    event.button === 0 &&
    !event.altKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.shiftKey
  );
}

/** The link a plain click follows to another page of this origin. */
function clickedPageLink(event: MouseEvent) {
  if (!isPlainClick(event) || !(event.target instanceof Element)) return;
  const link = event.target.closest<HTMLAnchorElement>(
    "a[href]:not([target]):not([download])",
  );
  const href = link?.getAttribute("href")?.trim();
  if (!link || !href || href.startsWith("#")) return;
  if (
    link.origin !== link.ownerDocument.location.origin ||
    (link.protocol !== "https:" && link.protocol !== "http:")
  )
    return;
  return { link, href };
}

function emptySubscription() {
  return () => {};
}

function useHasHydrated() {
  return useSyncExternalStore(
    emptySubscription,
    () => true,
    () => false,
  );
}

function AccountMenuSurface({ children }: { children: ReactNode }) {
  const hydrated = useHasHydrated();
  return (
    <div className={css.accountMenu} data-account-menu="" inert={!hydrated}>
      {children}
    </div>
  );
}

export function AppFrame({
  released,
  restrictedTo,
  navItems,
  personalSettingsNavItems,
  multipleLanguages,
  pageNav = [],
  spacePageHrefs,
  filteredPageSearch = false,
  namespaceMenuEnd,
  frameDialogs,
  rail,
  namespace,
  counts,
  viewer,
  area,
  spaces,
  spaceId,
  section,
  breadcrumb,
  title,
  phoneHeaderEnd,
  onInboxKey,
  initialPanel,
  initialSearch,
  pageKey,
  singleKeyShortcuts,
  helpEmail,
  singleKeyShortcutsRefused,
  onSingleKeyShortcutsChange,
  spacePageLayout,
  appearance,
  phoneNotificationsSummary,
  onInboxNavigate,
  scrollPhoneWorkspace,
  scrollDesktopNavigation,
  hideDesktopHeader,
  phoneWorkspaceFooter,
  hidePhoneWorkspaceFooter,
  phonePage,
  phoneMeOpen = false,
  settingsNamespace,
  back,
  searchGroups,
  searchRecent,
  onSearchOpenChange,
  onSearchQuery,
  searchFound,
  searchPending,
  searchFailed,
  onSearchRetry,
  sectionSearch,
  onSearchSelect,
  onCreateSpace,
  createSpaceDisabled,
  onOpenSpaceJoinPrompt,
  onLeaveSpace,
  onSpaceOrderChange,
  onNavigate,
  hostPage,
  onSignOut,
  settingsNavigation,
  accountLinks,
  pageRoutes,
  children,
}: AppFrameProps): ReactNode {
  const hydrated = useHasHydrated();
  const currentSpace = useContext(FrameSpaceScope);
  const webBase = useContext(FrameWebBase);
  const frameHref = (id: RouteId) =>
    namespacedHref(
      webBase,
      webBase + routePath(id),
      namespace.slug,
      pageRoutes,
    );
  const t = useTranslations();
  const accountLabels: UserMenuLabels = {
    profile: t("web.shell.pageNames.settings_profile"),
    settings: t("web.shell.pageNames.settings"),
    help: t("web.shell.account.help"),
    helpKey: t("web.shell.account.helpKey"),
    signOut: t("web.shell.account.signOut"),
    theme: t("web.shell.account.theme"),
    themes: {
      light: t("web.shell.account.themeLight"),
      dark: t("web.shell.account.themeDark"),
      system: t("web.shell.account.themeSystem"),
    },
  };
  const [portalCount, setPortalCount] = useState(0);
  const [footerHost, setFooterHost] = useState<HTMLDivElement | null>(null);
  const [phoneActionsHost, setPhoneActionsHost] =
    useState<HTMLDivElement | null>(null);
  const [headerActionsHost, setHeaderActionsHost] =
    useState<HTMLSpanElement | null>(null);
  const [headerActionsCount, setHeaderActionsCount] = useState(0);
  const [headerEndHost, setHeaderEndHost] = useState<HTMLDivElement | null>(
    null,
  );
  const phoneHeaderEndSlot = useMemo<PhoneHeaderEndSlot>(
    () => ({ host: headerEndHost }),
    [headerEndHost],
  );
  const mountPortalFooter = useCallback(() => {
    setPortalCount((count) => count + 1);
    return () => {
      setPortalCount((count) => Math.max(0, count - 1));
    };
  }, []);
  const mountHeaderActions = useCallback(() => {
    setHeaderActionsCount((count) => count + 1);
    return () => {
      setHeaderActionsCount((count) => Math.max(0, count - 1));
    };
  }, []);
  const phoneHeaderActionsSlot = useMemo<PhoneHeaderActionsSlot>(
    () => ({ host: headerActionsHost, mount: mountHeaderActions }),
    [headerActionsHost, mountHeaderActions],
  );
  const [meOpen, setMeOpen] = useState(false);
  const hideFooter = hidePhoneWorkspaceFooter || meOpen || phoneMeOpen;
  const phoneFooterSlot = useMemo<PhoneFooterSlot | null>(
    () =>
      phoneWorkspaceFooter != null
        ? null
        : {
            host: footerHost,
            mount: mountPortalFooter,
            hidden: hideFooter,
          },
    [footerHost, hideFooter, mountPortalFooter, phoneWorkspaceFooter],
  );
  const hasMountedPhoneFooter =
    phoneWorkspaceFooter == null && !hideFooter && portalCount > 0;
  const resolvedPhoneFooter = hideFooter
    ? undefined
    : (phoneWorkspaceFooter ??
      (hasMountedPhoneFooter ? (
        <div ref={setFooterHost} className={css.phoneFooterHost} />
      ) : undefined));
  const [searchOpen, setSearchOpen] = useState(initialPanel === "search");
  const [helpOpen, setHelpOpen] = useState(initialPanel === "shortcuts");
  const [agentNoticeShell, setAgentNoticeShell] = useState(false);
  const [searchedPage, setSearchedPage] = useState(pageKey);
  if (searchedPage !== pageKey) {
    setSearchedPage(pageKey);
    setSearchOpen(false);
  }
  useEffect(() => {
    onSearchOpenChange?.(false);
    // Sync parent open state whenever navigation changes pageKey.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pageKey]);
  const meOrigin = useRef<HTMLElement | null>(null);
  const skipMeFocus = useRef(false);
  const [scopeMenu, setScopeMenu] = useState<{
    anchor: HTMLElement;
    origin: HTMLElement;
    focus?: "first" | "popup";
  }>();
  const [arranging, setArranging] = useState(false);
  const [orderOutcome, setOrderOutcome] = useState<"saved" | "canceled">();
  const frameController = useContext(FrameContext);
  const [localSpace, setLocalSpace] = useState<{
    id: string;
    section?: SpaceSection;
  }>();
  const lastSpace = frameController ? frameController.lastSpace : localSpace;
  const frameRoot = useRef<HTMLDivElement>(null);
  const [localSearch, setLocalSearch] =
    useState<AppFrameProps["sectionSearch"]>();
  const registeredInboxKey = useRef<((key: string) => boolean) | undefined>(
    undefined,
  );
  const [hasRegisteredInboxKey, setHasRegisteredInboxKey] = useState(false);
  const registerInboxKey = useCallback(
    (handler: ((key: string) => boolean) | undefined) => {
      registeredInboxKey.current = handler;
      setHasRegisteredInboxKey(handler !== undefined);
      return () => {
        if (registeredInboxKey.current === handler) {
          registeredInboxKey.current = undefined;
          setHasRegisteredInboxKey(false);
        }
      };
    },
    [],
  );
  const pendingSearch = useRef<(() => void) | undefined>(undefined);
  const cancelPendingSearch = useCallback(() => {
    pendingSearch.current?.();
    pendingSearch.current = undefined;
  }, []);
  useEffect(() => {
    return () => {
      cancelPendingSearch();
    };
  }, [cancelPendingSearch, pageKey, namespace.id, spaceId]);
  const captureLocalSearch = useCallback(() => {
    const control = findPageSearch(frameRoot.current);
    const label = control?.getAttribute("aria-label");
    setLocalSearch(
      control && label
        ? {
            label,
            onSelect: (words) => {
              // Resolve live at activation in case layout resized while Search was open.
              if (
                !focusPageSearch(frameRoot.current, words, (cancel) => {
                  pendingSearch.current = cancel;
                })
              ) {
                if (control instanceof HTMLButtonElement) control.click();
                else control.focus();
              }
            },
          }
        : undefined,
    );
  }, []);
  useEffect(() => {
    if (sectionSearch || searchOpen) return;
    const tick = requestAnimationFrame(() => {
      captureLocalSearch();
    });
    return () => {
      cancelAnimationFrame(tick);
    };
  }, [captureLocalSearch, searchOpen, helpOpen, sectionSearch, pageKey]);
  const fallbackSearch = sectionSearch ?? localSearch;
  const helpOrigin = useRef<HTMLElement>(null);
  const chord = useRef<{ key: string; time: number }>(undefined);
  const searchOrigin = useRef<HTMLElement>(null);
  const phoneSearchTrigger = useRef<HTMLButtonElement>(null);
  const phoneNamespaceTrigger = useRef<HTMLButtonElement>(null);
  const desktopNamespaceTrigger = useRef<HTMLButtonElement>(null);
  const namespaceMenuButton = useCallback(() => {
    for (const node of [
      phoneNamespaceTrigger.current,
      desktopNamespaceTrigger.current,
    ]) {
      if (node?.isConnected && node.getClientRects().length > 0) return node;
    }
    return null;
  }, []);
  const namespaceDismissedOutside = useRef(false);
  const personalLinks = accountLinks?.personal;
  const meLinks = resolvePersonalLinks(
    webBase,
    {
      released,
      restrictedTo,
      multipleLanguages,
      namespace: namespace.slug,
      namespaceId: namespace.id,
    },
    personalLinks,
  );
  const allowedRoute = (id: RouteId) =>
    routeIsVisible({ released, restrictedTo }, id);
  const profileHref = allowedRoute("settings_profile")
    ? (personalLinks?.profile ?? frameHref("settings_profile"))
    : undefined;
  const settingsHref = allowedRoute("settings")
    ? (personalLinks?.settings ?? frameHref("settings"))
    : undefined;
  const sparseAccountLinks = !profileHref || !settingsHref;
  const areaLinks = {
    home: personalLinks?.home,
    inbox: personalLinks?.inbox,
    feed: personalLinks?.feed,
    agents: personalLinks?.agents,
  };
  const canOpenNamespace = allowedRoute("namespace");
  const allSpacesHref = canOpenNamespace
    ? namespace.href
    : restrictedTo == null
      ? frameHref("start")
      : undefined;
  const inboxCount = counts.waiting;
  const newResults = (counts.newWork ?? 0) > 0;
  const inboxUnread = counts.unread > 0;
  // New results show beside the count of what waits; other updates only when nothing waits.
  const inboxDot = newResults || (inboxCount === 0 && inboxUnread);
  const namedSearch = isReleased("search_by_name", released);
  const canSearch =
    (restrictedTo == null || filteredPageSearch) &&
    (namedSearch || isReleased("search_by_key", released)) &&
    searchGroups !== undefined &&
    onSearchSelect !== undefined;
  const space =
    spaces.find(({ id }) => id === spaceId) ??
    (currentSpace?.id === spaceId ? currentSpace : undefined);
  const inSpace = area === "spaces" && space != null;
  const activeSection = section ?? undefined;
  if (
    !frameController &&
    inSpace &&
    (lastSpace?.id !== space.id || lastSpace.section !== activeSection)
  ) {
    setLocalSpace({ id: space.id, section: activeSection });
  }
  function spaceDestination(entry: FrameSpace, preferred?: SpaceSection) {
    const available = sectionsFor(entry, released, restrictedTo);
    const selected = available.find(({ id }) => id === preferred);
    if (selected) return spaceSectionAddress(entry.href, selected.route);
    const hostPage = spacePageHrefs?.[entry.id];
    if (hostPage && spaceId && pageNav.some(({ current }) => current))
      return hostPage;
    if (allowedRoute("space")) return entry.href;
    const [fallback] = available;
    return fallback
      ? spaceSectionAddress(entry.href, fallback.route)
      : hostPage;
  }
  const hasSpacePages = isReleased("space_pages", released);
  const switcherSpaces =
    restrictedTo == null
      ? spaces
      : hasSpacePages
        ? spaces.filter((entry) => spaceDestination(entry) !== undefined)
        : [];
  const canSwitchSpaces = hasSpacePages && switcherSpaces.length > 0;
  const returnSpace = canSwitchSpaces
    ? switcherSpaces.find(
        ({ id }) => id === (inSpace ? space.id : lastSpace?.id),
      )
    : undefined;
  const returnHref =
    returnSpace &&
    spaceDestination(returnSpace, inSpace ? activeSection : lastSpace?.section);
  const [firstSpace] = switcherSpaces;
  const spacesHref =
    returnHref ?? allSpacesHref ?? (firstSpace && spaceDestination(firstSpace));
  const canShowSpaces =
    canOpenNamespace ||
    canSwitchSpaces ||
    (restrictedTo == null && hasSpacePages);
  const visibleRail = defaultRail.filter((id) => {
    if (id === "search") return canSearch;
    if (id === "spaces") return canShowSpaces;
    return (
      (rail === undefined || rail.includes(id)) && allowedRoute(areaRoutes[id])
    );
  });
  const availableShortcuts = shortcuts(t).filter(({ id, surface, route }) => {
    if (
      (surface !== undefined && !isReleased(surface, released)) ||
      (!singleKeyShortcuts && !alwaysOnShortcuts.has(id))
    )
      return false;
    if (route)
      return allowedRoute(route) && visibleRail.some((area) => area === id);
    if (id === "spaces") return canSwitchSpaces;
    if (id === "search") return canSearch;
    if (id === "page-search") return canSearch || Boolean(fallbackSearch);
    if (sparseAccountLinks && area === "inbox") {
      if (id === "files" || id === "compare" || id === "answer") return false;
      if (id === "list-focus" || id === "open-item")
        return onInboxKey !== undefined || hasRegisteredInboxKey;
    }
    return true;
  });
  const searchKeys =
    availableShortcuts.find(({ id }) => id === "search")?.keys ?? [];
  const pageSearchKeys =
    availableShortcuts.find(({ id }) => id === "page-search")?.keys ?? [];
  const helpKeyAvailable = availableShortcuts.some(({ id }) => id === "help");
  const allPageSearchKeys = singleKeyShortcuts
    ? (shortcuts(t).find(({ id }) => id === "page-search")?.keys ?? [])
    : [];
  const searchKeyHint = [
    ...searchKeys,
    ...(fallbackSearch ? [] : pageSearchKeys),
  ]
    .map((key) => key.replace("⌘", "Meta+").replace("Ctrl+", "Control+"))
    .join(" ");
  const openInbox = personalLinks ? undefined : onInboxNavigate;
  const showMe =
    isReleased("me_tab", released) &&
    (restrictedTo == null || restrictedTo.includes("settings"));
  const compactAccount = !showMe;
  const routeKey =
    frameController?.path ??
    (typeof window !== "undefined" ? window.location.pathname : undefined);
  useMeSheetHistory(
    showMe && !settingsNavigation,
    (open) => {
      if (open) skipMeFocus.current = false;
      setMeOpen(open);
    },
    routeKey,
  );

  function openMe(invoker: HTMLElement) {
    skipMeFocus.current = false;
    meOrigin.current = invoker;
    pushMeHistoryState();
    setMeOpen(true);
  }

  function closeMe(skipFocus = false) {
    skipMeFocus.current = skipFocus;
    setMeOpen(false);
    popMeHistoryState();
  }

  function followMeLink(event: MouseEvent, href: string) {
    if (!isPlainLinkClick(event)) return;
    event.preventDefault();
    skipMeFocus.current = true;
    clearMeHistoryFlag();
    setMeOpen(false);
    if (frameController?.navigate) void frameController.navigate(href);
    else onNavigate(href);
  }

  const showSpaceChanges = isReleased("seen_state", released);
  const changed = showSpaceChanges && spaces.some((entry) => entry.changed);
  const visibleSections = space
    ? sectionsFor(space, released, restrictedTo)
    : [];
  const defaultSection = visibleSections[0]?.id;
  const selectedSection =
    section === null ||
    pageNav.some((item) => item.place === "spaces" && item.current)
      ? undefined
      : visibleSections.find(({ id }) => id === (section ?? defaultSection));
  const routeItems = (place: PageNavItem["place"]): AppShellItem[] =>
    pageNav
      .filter((item) => item.place === place)
      .map(({ id, label, href, current }) => ({
        id: `page:${id}`,
        label,
        href,
        current,
        icon: Blocks,
      }));
  const sectionLinks = space
    ? [
        ...visibleSections.map(({ id, labelKey, icon, route, lead }) => ({
          id,
          label: t(labelKey),
          icon,
          lead,
          href: spaceSectionAddress(space.href, route),
          current: id === selectedSection?.id,
        })),
        ...routeItems("spaces"),
      ]
    : [];
  const taskRecordReader =
    inSpace &&
    selectedSection?.id === "tasks" &&
    breadcrumb?.ancestors.at(-1)?.href ===
      spaceSectionAddress(space.href, selectedSection.route) &&
    !spacePageLayout &&
    scrollPhoneWorkspace === false &&
    phoneWorkspaceFooter == null;

  useEffect(() => {
    if (initialPanel !== "spaces") return;
    const frame = requestAnimationFrame(() => {
      const anchor = [
        ...(frameRoot.current?.querySelectorAll<HTMLElement>(
          'nav [data-area="spaces"]',
        ) ?? []),
      ].find((node) => node.getClientRects().length > 0);
      if (anchor) {
        setScopeMenu({ anchor, origin: anchor, focus: "first" });
      }
    });
    return () => {
      cancelAnimationFrame(frame);
    };
  }, [initialPanel]);

  function showHelp() {
    const focused = document.activeElement;
    const phoneMe = frameRoot.current?.querySelector<HTMLElement>(
      'nav[data-shell-nav="sections"] [data-area="me"]',
    );
    const visiblePhoneMe = phoneMe?.getClientRects().length ? phoneMe : null;
    const accounts = [
      ...(frameRoot.current?.querySelectorAll<HTMLElement>(
        "[data-account-menu] button",
      ) ?? []),
    ];
    const account =
      accounts.find((node) => node.getClientRects().length > 0) ?? accounts[0];
    helpOrigin.current =
      focused instanceof HTMLElement &&
      !focused.closest('[role="menu"], [role="dialog"]')
        ? focused
        : (visiblePhoneMe ?? account ?? null);
    setHelpOpen(true);
  }

  function closeHelp(open: boolean) {
    setHelpOpen(open);
    if (!open)
      requestAnimationFrame(() => {
        helpOrigin.current?.focus({ preventScroll: true });
      });
  }

  const navigation: AppShellItem[] = visibleRail.map((id) => ({
    id,
    label: t(areaItems[id].labelKey),
    icon: areaItems[id].icon,
    href:
      id === "spaces"
        ? spacesHref
        : id === "search"
          ? undefined
          : (areaLinks[id] ?? frameHref(areaRoutes[id])),
    current:
      id === "search"
        ? searchOpen
        : !agentNoticeShell &&
          !searchOpen &&
          !meOpen &&
          !phoneMeOpen &&
          id === area,
    count: id === "inbox" ? inboxCount : undefined,
    changed: (id === "spaces" && changed) || (id === "inbox" && inboxDot),
    description:
      id === "inbox" && inboxCount > 0
        ? newResults
          ? t("web.shell.inboxMark.waitingAndNew")
          : t("web.shell.frame.waitingOnYou")
        : id === "spaces" && changed
          ? t("web.shell.frame.spaceChanged")
          : id === "inbox" && inboxDot
            ? newResults
              ? t("web.shell.inboxMark.newResults")
              : t("web.shell.frame.unreadUpdates")
            : undefined,
    onClick:
      id === "search"
        ? (event) => {
            showSearch(event.currentTarget);
          }
        : id === "inbox" && openInbox
          ? (event) => {
              if (!isPlainClick(event)) return;
              event.preventDefault();
              if (meOpen || phoneMeOpen) {
                clearMeHistoryFlag();
                setMeOpen(false);
                settingsNavigation?.onCloseMe?.();
              }
              openInbox();
            }
          : meOpen || phoneMeOpen
            ? (event) => {
                if (!isPlainClick(event)) return;
                clearMeHistoryFlag();
                setMeOpen(false);
                settingsNavigation?.onCloseMe?.();
              }
            : undefined,
  }));

  const meTab: AppShellItem = {
    id: "me",
    label: t("web.shell.frame.me"),
    icon: User,
    current:
      meOpen ||
      (settingsNavigation != null &&
        (settingsNavigation.current == null ||
          settingsNavigation.current === "me")) ||
      (restrictedTo == null && area === "agents"),
    onClick: (event) => {
      if (!isPlainClick(event)) return;
      event.preventDefault();
      if (settingsNavigation) settingsNavigation.onOpenMe(event.currentTarget);
      else openMe(event.currentTarget);
    },
  };
  const leavingMe = meOpen || phoneMeOpen;
  function dismissMeForTab(
    inner?: AppShellItem["onClick"],
  ): AppShellItem["onClick"] {
    if (!leavingMe) return inner;
    return (event) => {
      if (isPlainClick(event)) {
        clearMeHistoryFlag();
        setMeOpen(false);
        settingsNavigation?.onCloseMe?.();
      }
      inner?.(event);
    };
  }
  function phoneSpaceTab(item: AppShellItem): AppShellItem {
    return {
      ...item,
      href: allSpacesHref ?? item.href,
      onClick:
        !leavingMe &&
        area === "spaces" &&
        !inSpace &&
        (restrictedTo == null ? spaces.length > 0 : canSwitchSpaces)
          ? (event) => {
              if (!isPlainClick(event)) return;
              event.preventDefault();
              setScopeMenu({
                anchor: event.currentTarget,
                origin: event.currentTarget,
                focus: "popup",
              });
            }
          : leavingMe
            ? dismissMeForTab()
            : undefined,
    };
  }
  const hostItems: AppShellItem[] = (navItems ?? []).map(
    ({ id, label, href }) => ({
      id: `host:${id}`,
      label,
      icon: Blocks,
      href: namespacedHref(webBase, href, namespace.slug, pageRoutes),
      current: false,
    }),
  );
  const phoneTabs: AppShellItem[] = [
    ...navigation
      .filter(
        ({ id }) =>
          id !== "search" &&
          (restrictedTo != null || !showMe || id !== "agents"),
      )
      .map((item) => ({
        ...(item.id === "spaces" ? phoneSpaceTab(item) : item),
        current:
          !agentNoticeShell && !meOpen && !phoneMeOpen && item.id === area,
      })),
    ...(showMe ? [meTab] : []),
    ...routeItems("rail").map((item) => ({
      ...item,
      onClick: dismissMeForTab(item.onClick),
    })),
    ...routeItems("tabs").map((item) => ({
      ...item,
      onClick: dismissMeForTab(item.onClick),
    })),
    ...hostItems.map((item) => ({
      ...item,
      onClick: dismissMeForTab(item.onClick),
    })),
  ];

  const scopeFor = (entry: FrameSpace): AppShellScope => ({
    id: entry.id,
    label: entry.name,
    icon: spaceIcons.get(entry.icon) ?? Layers,
    tone: spaceTones[entry.tint],
    changed: showSpaceChanges && entry.changed,
    count: counts.spaces[entry.id] ?? entry.waiting,
    pinned: isReleased("space_order", released) && entry.pinned,
  });
  const scopes = switcherSpaces.map(scopeFor);
  const selectedScope = space && scopeFor(space);
  const allSpacesScope: AppShellScope = {
    id: "all-spaces",
    label: allSpacesHref
      ? t("web.shell.frame.allSpaces")
      : t(areaItems.spaces.labelKey),
    icon: Layers,
    tone: "tint-1",
  };
  function spaceMenuParts() {
    if (
      !inSpace ||
      !hasSpacePages ||
      (restrictedTo != null && !allowedRoute("space_members"))
    )
      return undefined;
    const current = space;
    const { peopleCount, agentCount } = current;
    const onOpenSettings =
      current.lead &&
      isReleased("space_settings", released) &&
      (restrictedTo == null || allowedRoute("space_settings"))
        ? () => {
            onNavigate(spaceSectionAddress(current.href, "space_settings"));
          }
        : undefined;
    const onOpenJoinPrompt =
      !current.closed && onOpenSpaceJoinPrompt
        ? () => {
            onOpenSpaceJoinPrompt(current.id);
          }
        : undefined;
    const onLeave =
      !current.closed && onLeaveSpace
        ? () => {
            onLeaveSpace(current.id);
          }
        : undefined;
    if (!onOpenSettings && !onOpenJoinPrompt && !onLeave) return undefined;
    const hasCounts = peopleCount !== undefined && agentCount !== undefined;
    return {
      onOpenSettings,
      onOpenJoinPrompt,
      onLeave,
      phoneMenu:
        hasCounts || onOpenJoinPrompt
          ? {
              spaceName: current.name,
              peopleCount: hasCounts ? peopleCount : undefined,
              agentCount: hasCounts ? agentCount : undefined,
              onOpenMembers: () => {
                onNavigate(spaceSectionAddress(current.href, "space_members"));
              },
              onOpenJoinPrompt,
              onLeave,
            }
          : undefined,
    };
  }
  const spaceMenu = spaceMenuParts();
  function scopeSwitcher(
    current: AppShellScope,
    compact: boolean,
    menu?: {
      anchor: HTMLElement;
      origin: HTMLElement;
      focus?: "first" | "popup";
    },
  ) {
    const label = t("web.shell.frame.switchSpace", { name: current.label });
    const count = current.count;
    const hasCount = count != null && Number.isInteger(count) && count > 0;
    return (
      <AppShellScopeSwitcher
        currentSpaceMenu={
          compact && spaceMenu?.phoneMenu ? (
            <SpaceMenu {...spaceMenu.phoneMenu} phone />
          ) : undefined
        }
        currentSpaceFoot={
          spaceMenu && (
            <SpaceMenuFoot
              onOpenJoinPrompt={
                compact && spaceMenu.phoneMenu
                  ? undefined
                  : spaceMenu.onOpenJoinPrompt
              }
              onLeave={spaceMenu.onLeave}
              onOpenSettings={compact ? spaceMenu.onOpenSettings : undefined}
            />
          )
        }
        onArrange={
          isReleased("space_order", released) && onSpaceOrderChange
            ? () => {
                setOrderOutcome(undefined);
                setArranging(true);
              }
            : undefined
        }
        open={menu ? true : undefined}
        focusOnOpen={menu?.focus}
        onOpenChange={
          menu
            ? (open, details) => {
                if (open) return;
                const { origin, anchor } = menu;
                setScopeMenu(undefined);
                if (details.reason !== "escape-key") return;
                requestAnimationFrame(() => {
                  const active = document.activeElement;
                  if (active && active !== document.body) return;
                  const railAnchor =
                    frameRoot.current?.querySelector<HTMLElement>(
                      'nav[data-shell-nav="areas"] [data-area="spaces"]',
                    );
                  const fallback = [origin, anchor, railAnchor].find(
                    (node) => node !== document.body && canReceiveFocus(node),
                  );
                  fallback?.focus({ preventScroll: true });
                });
              }
            : undefined
        }
        anchor={menu?.anchor}
        finalFocus={menu?.origin}
        scopes={scopes}
        current={current}
        label={
          !compact && !menu && hasCount
            ? t("web.shell.frame.switchSpaceWaiting", {
                name: current.label,
                count,
              })
            : label
        }
        parentLabel={namespaceLabel()}
        groupLabel={t("web.shell.frame.yourSpaces")}
        allLabel={allSpacesScope.label}
        createLabel={t("web.shell.frame.createSpace")}
        onCreate={onCreateSpace}
        createDisabled={createSpaceDisabled}
        compact={compact}
        onSelect={(id) => {
          const next = switcherSpaces.find((entry) => entry.id === id);
          if (!next) return;
          const destination =
            restrictedTo == null ? next.href : spaceDestination(next);
          if (destination) onNavigate(destination);
        }}
        onAll={() => {
          const destination = allSpacesHref ?? spacesHref;
          if (destination) onNavigate(destination);
        }}
      />
    );
  }

  function namespaceLabel(rail = false) {
    const { name, person } = namespace;
    if (person === undefined) {
      return (
        <span className={css.namespaceName} title={name}>
          {name}
        </span>
      );
    }
    return (
      <>
        <span
          className={css.namespaceName}
          data-person={rail ? "rail" : "line"}
          // `auto` skips the name's `bdi`, so the parts run in the message's own direction.
          dir="auto"
          title={name}
          aria-hidden={rail || undefined}
        >
          {personOrgParts(t, rail ? shortName(person) : person)}
        </span>
        {rail && <VisuallyHidden>{name}</VisuallyHidden>}
      </>
    );
  }

  function namespaceIdentity({
    compact,
    interactive = true,
  }: {
    compact: boolean;
    interactive?: boolean;
  }) {
    const hasMenuEnd = filled(namespaceMenuEnd);
    const hasMenu = Boolean(namespace.settingsHref) || hasMenuEnd;
    const className = hasMenu
      ? [css.namespaceIdentity, css.namespaceTrigger].join(" ")
      : css.namespaceIdentity;
    const identity = (
      <>
        <Tile
          {...(namespace.logo
            ? {
                image: {
                  src: namespace.logo,
                  fallbackLetter: namespace.initial,
                },
              }
            : { letter: namespace.initial })}
          size={compact ? "phone" : "md"}
          tone="inverse"
          variant="label"
        />
        {/* Keeps the letter and the name two words, as the trigger's label has them. */}{" "}
        {namespaceLabel(!compact)}
        {compact && hasMenu && <Icon icon={ChevronDown} size="sm" />}
      </>
    );
    if (!hasMenu || !interactive) {
      return (
        <div className={className} data-compact={compact || undefined}>
          {identity}
        </div>
      );
    }
    const settingsLabel = t("web.shell.frame.namespaceSettings", {
      name: namespace.name,
    });
    return (
      <Menu
        defaultOpen={initialPanel === "namespace"}
        presentation={compact ? "sheet" : undefined}
        onOpenChange={
          compact
            ? (open, { reason }) => {
                namespaceDismissedOutside.current =
                  !open && reason === "outside-press";
              }
            : undefined
        }
        onOpenChangeComplete={
          compact
            ? (open) => {
                if (!open && namespaceDismissedOutside.current) {
                  namespaceDismissedOutside.current = false;
                  if (document.activeElement === document.body) {
                    phoneNamespaceTrigger.current?.focus({
                      preventScroll: true,
                    });
                  }
                }
              }
            : undefined
        }
      >
        <MenuTrigger
          ref={compact ? phoneNamespaceTrigger : desktopNamespaceTrigger}
          data-namespace-menu-trigger=""
          aria-label={t("web.shell.frame.namespaceMenu", {
            initial: namespace.initial,
            name: namespace.name,
          })}
          className={className}
          data-compact={compact || undefined}
        >
          {identity}
        </MenuTrigger>
        <MenuContent
          aria-label={namespace.name}
          side={compact ? "bottom" : "end"}
        >
          {namespace.settingsHref && (
            <MenuItem
              label={settingsLabel}
              data-namespace-settings=""
              render={<a href={namespace.settingsHref} />}
            >
              <Icon icon={Settings} />
              <span className={css.namespaceMenuLabel}>{settingsLabel}</span>
            </MenuItem>
          )}
          {namespace.settingsHref && hasMenuEnd && <MenuSeparator />}
          {namespaceMenuEnd}
        </MenuContent>
      </Menu>
    );
  }

  function accountMenu(compact = false) {
    const customized = sparseAccountLinks || !helpKeyAvailable;
    const theme = isReleased("appearance", released) ? appearance : undefined;
    const menu = (
      <UserMenu
        labels={accountLabels}
        name={viewer.name}
        email={viewer.email}
        initials={viewer.initial}
        label={t("web.shell.frame.yourAccount", {
          initial: viewer.initial,
          name: viewer.name,
        })}
        placement="rail"
        presentation={compact ? "auto" : undefined}
        railLabel={compact ? undefined : shortName(viewer.name)}
        appearance={customized ? undefined : theme}
        actions={{
          profile: { href: profileHref },
          settings: { href: settingsHref },
          help: { onSelect: showHelp },
          signOut: { onSelect: onSignOut },
        }}
      >
        {customized ? (
          <AccountMenuItems
            labels={accountLabels}
            profile={profileHref}
            settings={settingsHref}
            helpKey={helpKeyAvailable}
            appearance={theme}
            onHelp={showHelp}
            onSignOut={onSignOut}
          />
        ) : undefined}
      </UserMenu>
    );
    return <AccountMenuSurface>{menu}</AccountMenuSurface>;
  }

  function showSearch(origin: HTMLElement) {
    if (!sectionSearch) captureLocalSearch();
    searchOrigin.current = origin;
    setSearchOpen(true);
    onSearchOpenChange?.(true);
  }

  function changeSearchOpen(open: boolean) {
    if (open && !sectionSearch) captureLocalSearch();
    setSearchOpen(open);
    onSearchOpenChange?.(open);
    if (open) {
      const focused = document.activeElement;
      searchOrigin.current = focused instanceof HTMLElement ? focused : null;
      return;
    }
    const origin = searchOrigin.current;
    searchOrigin.current = null;
    requestAnimationFrame(() => {
      const active = document.activeElement;
      // Do not steal focus back when dismissal came from tapping another shell control.
      if (active && active !== document.body) return;
      const target = [
        origin,
        phoneSearchTrigger.current,
        frameRoot.current?.querySelector<HTMLElement>(
          'nav[data-shell-nav="areas"] [data-area="search"]',
        ),
      ].find(
        (element) =>
          element !== document.body &&
          element?.getClientRects().length &&
          !element.matches(":disabled"),
      );
      target?.focus({ preventScroll: true });
    });
  }

  const handleFrameShortcut = useEffectEvent((event: KeyboardEvent) => {
    if (
      event.defaultPrevented ||
      event.isComposing ||
      event.repeat ||
      event.altKey
    )
      return;

    const { key } = event;
    if (event.metaKey || event.ctrlKey) {
      const modifier = event.metaKey ? "⌘" : "Ctrl+";
      if (
        !event.shiftKey &&
        searchKeys.includes(`${modifier}${key.toUpperCase()}`)
      ) {
        event.preventDefault();
        changeSearchOpen(!searchOpen);
      }
      return;
    }
    if ((canSearch && searchOpen) || helpOpen) return;

    const target = event.composedPath()[0];
    if (
      target instanceof HTMLElement &&
      (target.isContentEditable ||
        target.closest(
          "input, textarea, select, [role=textbox], [role=searchbox], [role=menu], [role=dialog], [role=alertdialog], dialog, [role=listbox]",
        ))
    )
      return;

    if (allPageSearchKeys.includes(key)) {
      if (focusPageSearch(frameRoot.current)) {
        event.preventDefault();
      } else if (canSearch) {
        event.preventDefault();
        changeSearchOpen(true);
      }
      return;
    }

    const railElement = frameRoot.current?.querySelector(
      'nav[data-shell-nav="areas"]',
    );
    if (!railElement?.getClientRects().length) return;

    const chordBindings = availableShortcuts.filter(
      ({ id, route }) => route || id === "spaces",
    );
    const prior = chord.current;
    chord.current = chordBindings.some(({ keys }) => keys[0] === key)
      ? { key, time: event.timeStamp }
      : undefined;
    if (prior && event.timeStamp - prior.time <= 1000) {
      const binding = chordBindings.find(
        ({ keys }) => keys[0] === prior.key && keys[1] === key,
      );
      if (binding?.id === "spaces") {
        const anchor = railElement.querySelector<HTMLElement>(
          '[data-area="spaces"]',
        );
        if (anchor) {
          event.preventDefault();
          setScopeMenu({
            anchor,
            origin: target instanceof HTMLElement ? target : anchor,
            focus: "first",
          });
        }
        return;
      }
      if (binding?.route) {
        const href = navigation.find(({ id }) => id === binding.id)?.href;
        if (href) {
          event.preventDefault();
          if (binding.id === "inbox" && openInbox) openInbox();
          else onNavigate(href);
          return;
        }
      }
    }

    const matches = (id: string) =>
      availableShortcuts.some(
        (binding) => binding.id === id && binding.keys.includes(key),
      );
    const inboxHandler = onInboxKey ?? registeredInboxKey.current;
    if (matches("help")) {
      event.preventDefault();
      showHelp();
    } else if (
      area === "inbox" &&
      (matches("list-focus") ||
        (singleKeyShortcuts &&
          matches("open-item") &&
          !(
            target instanceof HTMLElement &&
            target.closest("button, a, summary, [role=button], [role=tab]")
          ))) &&
      inboxHandler?.(key)
    ) {
      event.preventDefault();
    } else if (matches("list-focus") && moveListFocus(frameRoot.current, key)) {
      event.preventDefault();
    }
  });

  useEffect(() => {
    function keydown(event: KeyboardEvent) {
      handleFrameShortcut(event);
    }
    document.addEventListener("keydown", keydown);
    return () => {
      document.removeEventListener("keydown", keydown);
    };
  }, []);

  function followShellLink(event: MouseEvent<HTMLDivElement>) {
    const clicked = clickedPageLink(event);
    if (!clicked || (!settingsNavigation && clicked.link.closest("main")))
      return;
    event.preventDefault();
    onNavigate(clicked.href);
  }

  // Taken before the link moves: a move that names no namespace loads the whole app again.
  function followHostLink(event: MouseEvent<HTMLDivElement>) {
    const href = hostPage ? clickedPageLink(event)?.link.href : undefined;
    if (
      !href ||
      namespacedHref(webBase, href, namespace.slug, pageRoutes) === href
    )
      return;
    event.preventDefault();
    onNavigate(href);
  }

  return (
    <div
      ref={frameRoot}
      className={taskRecordReader ? css.taskReader : undefined}
      onClick={followShellLink}
      onClickCapture={followHostLink}
    >
      <AppShell
        className={[css.appShell, taskRecordReader && css.taskShell]
          .filter(Boolean)
          .join(" ")}
        areas={[...navigation, ...routeItems("rail"), ...hostItems]}
        scrollPhoneWorkspace={
          taskRecordReader || scrollPhoneWorkspace || hasMountedPhoneFooter
        }
        scrollDesktopNavigation={
          scrollDesktopNavigation ||
          hostItems.length > 0 ||
          routeItems("rail").length > 0
        }
        hideDesktopHeader={hideDesktopHeader}
        phoneWorkspaceFooter={resolvedPhoneFooter}
        phonePage={
          phonePage ?? ((meOpen || phoneMeOpen) && showMe ? "full" : undefined)
        }
        phoneSearchOpen={searchOpen}
        overlay={({ compact }) =>
          canSearch && (
            <CommandPalette
              open={searchOpen}
              initialQuery={initialSearch}
              shortcuts={false}
              onOpenChange={changeSearchOpen}
              mode={namedSearch ? "named" : "key"}
              presentation={compact ? "phone" : "desktop"}
              placeholder={
                namedSearch
                  ? t("web.shell.frame.searchByName")
                  : t("web.shell.frame.searchByKey")
              }
              keyHint={t("web.shell.frame.searchKeyHint")}
              emptyMessage={
                searchFailed
                  ? t("web.shell.frame.searchFailed")
                  : t("web.shell.frame.searchNoMatches", {
                      namespace: namespace.name,
                    })
              }
              onQueryChange={onSearchQuery}
              found={searchFound}
              pending={searchPending}
              recent={searchRecent}
              onRetry={searchFailed ? onSearchRetry : undefined}
              sectionSearch={
                fallbackSearch && {
                  label: fallbackSearch.label,
                  onSelect: (words) => {
                    cancelPendingSearch();
                    // Move focus after the palette has restored its origin.
                    const raf = requestAnimationFrame(() => {
                      pendingSearch.current = undefined;
                      fallbackSearch.onSelect(words);
                    });
                    pendingSearch.current = () => {
                      cancelAnimationFrame(raf);
                    };
                  },
                }
              }
              groups={searchGroups}
              onSelect={onSearchSelect}
            />
          )
        }
        phoneTabs={phoneTabs}
        areasLabel={t("web.shell.frame.areas")}
        phoneTabsLabel={t("web.shell.frame.phoneNavigation")}
        namespaceMenu={namespaceIdentity({ compact: false })}
        account={accountMenu()}
        sidebar={
          settingsNavigation?.sidebar ??
          (!agentNoticeShell &&
          area === "spaces" &&
          (canSwitchSpaces || (restrictedTo == null && hasSpacePages)) ? (
            <Sidebar
              layout="shell"
              aria-label={
                selectedScope
                  ? t("web.shell.frame.spaceSections", {
                      name: selectedScope.label,
                    })
                  : t("web.shell.pageTitles.spaces")
              }
              header={
                <div className={css.spaceHeader}>
                  {scopeSwitcher(selectedScope ?? allSpacesScope, false)}
                </div>
              }
            >
              {sectionLinks.map(({ id, label, icon, href, current }) => (
                <SidebarItem key={id} icon={icon} href={href} current={current}>
                  {label}
                </SidebarItem>
              ))}
            </Sidebar>
          ) : undefined)
        }
        breadcrumb={
          (inSpace || area === "settings") && breadcrumb ? (
            <Breadcrumb
              label={t("web.shell.frame.youAreHere")}
              appearance={area === "settings" ? "settings" : undefined}
              {...breadcrumb}
            />
          ) : (
            (title ?? breadcrumb?.current)
          )
        }
        back={
          back && (
            <Button
              variant="ghost"
              leadingIcon={ArrowLeft}
              render={<a href={back.href} />}
            >
              {back.label}
            </Button>
          )
        }
        phoneIdentity={({ compact }) => {
          if (
            !agentNoticeShell &&
            inSpace &&
            selectedScope &&
            (restrictedTo == null || canSwitchSpaces)
          ) {
            return compact && scopeSwitcher(selectedScope, true);
          }
          if (compact) return namespaceIdentity({ compact: true });
          // CSS shows the phone logo before hydration without mounting another menu.
          return (
            !hydrated &&
            namespace.logo &&
            namespaceIdentity({ compact: true, interactive: false })
          );
        }}
        phoneSections={
          !agentNoticeShell &&
          inSpace &&
          sectionLinks.length > 0 && (
            <AppShellSections
              label={t("web.shell.frame.spaceSections", { name: space.name })}
              spaceName={space.name}
              sections={sectionLinks}
            />
          )
        }
        search={({ compact }) =>
          compact && (
            <>
              {canSearch && (
                <IconButton
                  ref={phoneSearchTrigger}
                  icon={Search}
                  label={t("web.shell.frame.search")}
                  data-area="search"
                  aria-haspopup="dialog"
                  aria-keyshortcuts={searchKeyHint || undefined}
                  onClick={(event) => {
                    showSearch(event.currentTarget);
                  }}
                />
              )}
              {inSpace && (
                <span
                  ref={setHeaderActionsHost}
                  className={
                    headerActionsCount > 0 ? css.phoneHeaderActions : undefined
                  }
                  hidden={headerActionsCount === 0}
                />
              )}
              {phoneHeaderEnd}
              <div ref={setHeaderEndHost} className={css.accountMenu} />
              {compactAccount && accountMenu(true)}
              <div ref={setPhoneActionsHost} className={css.phoneActionsHost} />
            </>
          )
        }
      >
        {({ compact }) => {
          const page =
            typeof children === "function"
              ? children({ compact, openHelp: showHelp })
              : children;
          return (
            <AgentNoticeShellContext.Provider value={setAgentNoticeShell}>
              <FrameCompact.Provider value={compact}>
                <FramePhoneActions.Provider value={phoneActionsHost}>
                  <FrameSingleKeys.Provider value={singleKeyShortcuts}>
                    <FrameInboxKey.Provider value={registerInboxKey}>
                      <FramePhoneHeaderEnd.Provider value={phoneHeaderEndSlot}>
                        <FramePhoneHeaderActions.Provider
                          value={phoneHeaderActionsSlot}
                        >
                          {/* Keep the wrapper mounted when a space leaves the list so editors keep their state. */}
                          <div
                            className={css.pageHost}
                            hidden={
                              compact && showMe && !settingsNavigation && meOpen
                            }
                          >
                            {spacePageLayout ? (
                              <div
                                className={css.spacePage}
                                data-compact={compact || undefined}
                              >
                                <FramePhoneFooter.Provider
                                  value={phoneFooterSlot}
                                >
                                  {page}
                                </FramePhoneFooter.Provider>
                              </div>
                            ) : (
                              <FramePhoneFooter.Provider
                                value={phoneFooterSlot}
                              >
                                {page}
                              </FramePhoneFooter.Provider>
                            )}
                          </div>
                        </FramePhoneHeaderActions.Provider>
                      </FramePhoneHeaderEnd.Provider>
                    </FrameInboxKey.Provider>
                  </FrameSingleKeys.Provider>
                </FramePhoneActions.Provider>
              </FrameCompact.Provider>
              {arranging && onSpaceOrderChange && (
                <ArrangeSpaces
                  spaces={spaces.map(({ id, name, pinned = false }) => ({
                    id,
                    name,
                    pinned,
                  }))}
                  phone={compact}
                  onSave={(order) => {
                    setArranging(false);
                    onSpaceOrderChange(order);
                    setOrderOutcome("saved");
                  }}
                  onCancel={() => {
                    setArranging(false);
                    setOrderOutcome("canceled");
                  }}
                />
              )}
              {compact &&
                showMe &&
                !settingsNavigation &&
                (() => {
                  const meOrg = meOrgSection({
                    webBase,
                    namespace,
                    settingsNamespace,
                    navigation: {
                      released,
                      restrictedTo,
                      namespace: namespace.slug,
                      namespaceId: namespace.id,
                    },
                    membersLabel: t("web.shell.pageNames.members"),
                  });
                  return (
                    <MeSheet
                      open={meOpen}
                      fetchSummaries={Boolean(frameController)}
                      base={webBase}
                      viewer={viewer}
                      released={released}
                      restrictedTo={restrictedTo}
                      personalLinks={meLinks}
                      personalSettingsNavItems={personalSettingsNavItems}
                      namespace={namespace.slug}
                      namespaceId={namespace.id}
                      orgHeading={meOrg.orgHeading}
                      orgRows={meOrg.orgRows}
                      current={area === "agents" ? "agents" : undefined}
                      summaries={
                        phoneNotificationsSummary
                          ? { notifications: phoneNotificationsSummary }
                          : undefined
                      }
                      helpEmail={helpEmail}
                      onNavigate={followMeLink}
                      onHelp={() => {
                        closeMe(true);
                        showHelp();
                      }}
                      onSignOut={() => {
                        skipMeFocus.current = true;
                        clearMeHistoryFlag();
                        setMeOpen(false);
                        onSignOut();
                      }}
                    />
                  );
                })()}
            </AgentNoticeShellContext.Provider>
          );
        }}
      </AppShell>
      {scopeMenu && canSwitchSpaces && (
        <nav aria-label={t("web.shell.frame.spaceSwitcher")}>
          {scopeSwitcher(
            selectedScope ?? allSpacesScope,
            Boolean(scopeMenu.anchor.closest('nav[data-shell-nav="sections"]')),
            scopeMenu,
          )}
        </nav>
      )}
      <VisuallyHidden role="status">
        {orderOutcome === "saved"
          ? t("web.shell.frame.orderSaved")
          : orderOutcome === "canceled"
            ? t("web.shell.frame.changesCanceled")
            : ""}
      </VisuallyHidden>
      <FrameShortcuts
        open={helpOpen}
        shortcuts={availableShortcuts}
        singleKeys={singleKeyShortcuts}
        helpEmail={helpEmail}
        apiReferenceHref={
          routeIsVisible({ released, restrictedTo }, "api_reference")
            ? basedRouteHref(webBase, "api_reference")
            : undefined
        }
        refused={singleKeyShortcutsRefused}
        onOpenChange={closeHelp}
        onSingleKeys={
          isReleased("single_key_shortcuts", released)
            ? onSingleKeyShortcutsChange
            : undefined
        }
      />
      <FrameNamespaceMenuButton.Provider value={namespaceMenuButton}>
        {frameDialogs}
      </FrameNamespaceMenuButton.Provider>
    </div>
  );
}
