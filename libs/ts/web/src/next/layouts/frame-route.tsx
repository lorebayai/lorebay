"use client";

import { useTranslations } from "#translator";
import { OutcomeRefresh } from "@lorebay/ui/outcome-line";
import { hasBasePath } from "next/dist/client/has-base-path";
import { removeBasePath } from "next/dist/client/remove-base-path";
import {
  usePathname,
  useRouter,
  useSearchParams,
  useSelectedLayoutSegments,
} from "next/navigation";
import {
  Activity,
  startTransition,
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useOptimistic,
  useRef,
  useState,
  useTransition,
  type ReactNode,
} from "react";
import { flushSync } from "react-dom";
import { z } from "zod";

import { isReleased } from "../../capabilities";
import {
  pageNavigation,
  pageSearchTargets,
} from "../../routes/page-navigation";
import { FrameContext } from "../../shell/frame-context";
import { takesNamespaceQuery } from "../../routes/namespace";
import { settingsRouteScope } from "../../routes/settings";
import {
  navigationTarget,
  withinBasePath,
  withPageQuery,
} from "../../routes/web-address";
import {
  allowedRouteHref,
  basedRouteHref,
  connectToolAddress,
  routeIsVisible,
} from "../../shell/route-navigation";
import { slugFromSpaceHref } from "../../views/spaces/space-address";
import {
  SpaceCreateDialog,
  useCreateSpace,
} from "../pages/space-create-dialog";
import { usePhone } from "../pages/use-phone";
import { AgentPanel, agentPanelRecord } from "./agent-panel";
import { useRecentVisits, useRecordSearch } from "./record-search";
import {
  HoldMove,
  MoveHeld,
  RegisterLeaveGuard,
  StartMove,
  WatchLiveSpace,
} from "./moved-address";
import { HoldDraft, type LeaveGuard } from "../../shell/hold-move";
import { KeptDraftOwner } from "../../shell/kept-draft";
import { useDraftSession } from "../../shell/draft-session";
import { forgetTypedText, hasDraftText } from "../../shell/typed-text";
import { DropMovedNotice } from "./space-moved";
import type { AppFrameProps } from "../../shell/app-frame";
import { PageRoutesContext } from "../../shell/page-routes";
import { useLiveStream } from "../../live/live-stream";
import { latestNavigation } from "../../live/navigation-start";
import { bindPageReader, sessionAddress } from "../../live/page-reads";
import { readerChangedHeader } from "../../live/session-headers";
import { liveStreamAddress } from "../../live/scope";
import { useWebSettings } from "../../shell/web-settings";
import {
  useLiveOutline,
  type LiveOutlinePage,
} from "../../live/use-live-outline";
import {
  isRouteId,
  createPageRoutes,
  pageRoute,
  type PageRouteEntry,
  matchRoute,
  routePath,
  routes,
  type Audience,
  type HintKind,
  type RouteId,
} from "../../routes";
import type { DeletedNotice } from "../../server/deleted-notice";
import type { FrameData } from "../../server/frame";
import {
  isUnansweredStatus,
  type ActionResult,
} from "../../shell/action-result";
import {
  AppFrame,
  FrameSpaceScope,
  FrameWebBase,
  spaceSectionAddress,
  type SpaceSection,
} from "../../shell/app-frame";
import { applyRootAppearance } from "../../shell/appearance";
import {
  AppNavigateScope,
  AppRefreshScope,
  noteChange,
  refreshPage,
  whenStayed,
} from "../../shell/navigation";
import {
  CountOfflineNotice,
  FrameOfflineRetry,
  ServerAway,
} from "../../shell/offline-retry";
import { AddressStateView } from "../../shell/not-found/address-state-view";
import {
  DeletedBanner,
  OfflineNotice,
  SignOutFailedNotice,
  SignedOutDraft,
} from "../../shell/state-view";
import { SignOutForm } from "../../shell/sign-out-form";
import {
  announceSignOut,
  useSessionWatch,
  useSignOutListener,
} from "../../shell/sign-out-signal";
import {
  CurrentLiveView,
  CurrentNamespace,
  CurrentPageHints,
  CurrentSpace,
  type PageHintListener,
} from "./current-namespace";

const railAreas = {
  home: "home",
  inbox: "inbox",
  feed: "feed",
  my_agents: "agents",
} as const satisfies Partial<Record<RouteId, string>>;

const spaceSections: Partial<Record<RouteId, SpaceSection | null>> = {
  goals: "goals",
  goal: "goals",
  goal_history: "goals",
  goal_live: "goals",
  goal_check_file: "goals",
  tasks: "tasks",
  task: "tasks",
  task_live: "tasks",
  knowledge: "knowledge",
  files: "files",
  file: "files",
  space_feed: "feed",
  space_members: "members",
  space_settings: "settings",
  request: null,
};

const shellMetadataHints: ReadonlySet<HintKind> = new Set([
  "spaces",
  "members",
  "display",
  "tenant",
]);

const shellHints: ReadonlySet<HintKind> = new Set([
  "inbox",
  "requests",
  "feed",
  ...shellMetadataHints,
]);

const structuralSwitcherHints: Partial<Record<RouteId, readonly HintKind[]>> = {
  feed: ["feed"],
  home: ["files"],
  inbox: ["requests", "tasks", "goals", "knowledge", "files"],
  namespace: ["spaces", "knowledge", "requests", "members", "agents"],
  members: ["members", "agents"],
  member: ["members", "agents"],
  audit_log: ["spaces", "members", "agents"],
  my_agents: ["tasks"],
  agent: ["tasks"],
  agent_registry: ["requests"],
};

const countsSchema = z.object({
  unread: z.number().int().nonnegative(),
  newWork: z.number().int().nonnegative(),
  waiting: z.number().int().nonnegative(),
  spaces: z.record(z.string(), z.number().int().nonnegative()),
  changedSpaces: z.array(z.uuid()).optional(),
  checkedSpaces: z.array(z.uuid()).optional(),
});

type CountsScope = {
  id: string;
  latest: number;
  pending: Set<string>;
  full: boolean;
};

function canOpen(
  audience: Audience,
  permissions: ReadonlySet<string>,
): boolean {
  if (typeof audience === "object") return permissions.has(audience.permission);
  return audience === "any" || audience === "signed_in";
}

function sameRouteMatch(
  left: ReturnType<typeof matchRoute>,
  right: ReturnType<typeof matchRoute>,
) {
  if (!left || !right || left.id !== right.id) return false;
  const leftKeys = Object.keys(left.params);
  const rightKeys = Object.keys(right.params);
  return (
    leftKeys.length === rightKeys.length &&
    leftKeys.every((key) => left.params[key] === right.params[key])
  );
}

function countsAddress(base: string, namespaceId: string, reader: string) {
  const url = new URL(base + "/web/counts");
  url.searchParams.set("namespace", namespaceId);
  url.searchParams.set("reader", reader);
  return url;
}

function pageArea(
  id: string | undefined,
  inNamespace: boolean,
  entry: PageRouteEntry | undefined,
) {
  if (entry && /^\/(?:\[namespace\]\/)?settings(?:\/|$)/u.test(entry.path))
    return "settings";
  if (id && !isRouteId(id)) return entry?.nav === "spaces" ? "spaces" : "host";
  if (id === "home" || id === "feed" || id === "inbox") return id;
  if (id === "request_link") return "inbox";
  if (id === "my_agents" || id === "agent") return "agents";
  if (
    id?.startsWith("settings") ||
    id === "namespace_settings" ||
    id === "member" ||
    entry?.nav === "namespace_settings"
  )
    return "settings";
  return inNamespace ? "spaces" : "inbox";
}

export default function FrameRoute({
  frame,
  reader,
  locale,
  direction,
  namespace,
  namespaceBanner,
  personalBanner,
  webBase,
  signOut,
  saveShortcuts,
  deleted,
  clearDeleted,
  children,
  panel,
}: {
  frame: FrameData;
  reader: string;
  locale: string;
  direction: string;
  namespace: {
    id: string;
    slug: string;
    kind: string;
    permissions: ReadonlySet<string>;
  };
  namespaceBanner?: ReactNode;
  personalBanner?: ReactNode;
  webBase: string;
  signOut: () => Promise<never>;
  saveShortcuts: (on: boolean) => Promise<ActionResult>;
  deleted?: DeletedNotice;
  clearDeleted?: (id: string) => Promise<void>;
  children: ReactNode;
  panel?: ReactNode;
}) {
  const t = useTranslations();
  useLayoutEffect(() => {
    document.documentElement.lang = locale;
    document.documentElement.dir = direction;
  }, [locale, direction]);
  const pages = useMemo(
    () => createPageRoutes(frame.hostPages, frame.pageNames),
    [frame.hostPages, frame.pageNames],
  );
  const pathname = usePathname();
  const router = useRouter();
  const base = webBase.replace(/\/+$/u, "");
  const { origin: baseOrigin, pathname: basePathname } = new URL(base);
  const basePath = basePathname.replace(/\/+$/u, "");
  const remainingBasePath = hasBasePath(basePath)
    ? removeBasePath(basePath).replace(/\/+$/u, "")
    : basePath;
  const path = withinBasePath(pathname, remainingBasePath)
    ? pathname.slice(remainingBasePath.length) || "/"
    : pathname;
  const agentPanelOpen =
    agentPanelRecord(useSelectedLayoutSegments("panel")) !== undefined;
  const childSegments = useSelectedLayoutSegments();
  const childPath =
    childSegments.length > 0 &&
    childSegments.every(
      (segment) => !segment.startsWith("/_") && segment !== "__DEFAULT__",
    )
      ? `/${childSegments.join("/")}`
      : undefined;
  const childMatch = childPath ? matchRoute(childPath, pages) : null;
  const [behind, setBehind] = useState(path);
  if (!agentPanelOpen && behind !== path) setBehind(path);
  const routedPath =
    childMatch && childPath ? childPath : agentPanelOpen ? behind : path;
  const match = matchRoute(routedPath, pages);
  const entry = match ? pageRoute(match.id, pages) : undefined;
  const pathMatch = matchRoute(path, pages);
  const panelOpen =
    agentPanelOpen || (match != null && !sameRouteMatch(match, pathMatch));
  const panelMatch = panelOpen ? pathMatch : null;
  const panelEntry = panelMatch ? pageRoute(panelMatch.id, pages) : undefined;
  const spaceAddress =
    match?.params.space &&
    (match.params.namespace === undefined ||
      match.params.namespace === namespace.slug)
      ? new URL(
          base +
            routePath("space", {
              namespace: namespace.slug,
              space: match.params.space,
            }),
        ).href
      : undefined;
  const openSpace = match?.params.space;
  const listed = spaceAddress
    ? frame.spaces.find(({ href }) => href === spaceAddress)
    : undefined;
  const [drawnSpace, setDrawnSpace] = useState<{
    namespace: string;
    space: FrameData["spaces"][number];
  }>();
  const drawSpace = useCallback(
    (namespace: string, space: FrameData["spaces"][number]) => {
      const page = { namespace, space };
      setDrawnSpace(page);
      return () => {
        setDrawnSpace((current) => (current === page ? undefined : current));
      };
    },
    [],
  );
  // A tab can outlast its space's address; losing the space remounts the page and drops typed text.
  const [kept, setKept] = useState<{ href: string; id: string }>();
  if (listed && (kept?.href !== listed.href || kept.id !== listed.id))
    setKept({ href: listed.href, id: listed.id });
  const currentSpace =
    listed ??
    (drawnSpace?.namespace === namespace.id &&
    drawnSpace.space.href === spaceAddress
      ? drawnSpace.space
      : undefined) ??
    (kept?.href === spaceAddress
      ? frame.spaces.find(({ id }) => id === kept?.id)
      : undefined);
  const spaceId = currentSpace?.id;
  const rail = Object.keys(routes)
    .filter(isRouteId)
    .flatMap((id) => {
      const entry = routes[id];
      if (entry.nav !== "rail" || !Object.hasOwn(railAreas, id)) return [];
      return isReleased(entry.surface, frame.released) &&
        canOpen(entry.audience, namespace.permissions) &&
        (frame.restrictedTo == null || frame.restrictedTo.includes(id))
        ? [railAreas[id as keyof typeof railAreas]]
        : [];
    });
  const switcher = frame.spaces
    .slice(0, 100)
    .map(({ id }: { id: string }) => id);
  const namespaceId = namespace.id;
  const personal = namespace.kind === "personal";
  const phone = usePhone();
  const [creatingSpace, setCreatingSpace] = useState(false);
  const spaceSlugs = useMemo(
    () =>
      new Set(
        frame.spaces.flatMap((entry) => {
          const slug = slugFromSpaceHref(entry.href);
          return slug ? [slug] : [];
        }),
      ),
    [frame.spaces],
  );
  const countsKey = `${reader}/${namespaceId}/${namespace.slug}`;
  const seenState = isReleased("seen_state", frame.released);
  const spaceSnapshot = seenState ? frame.spaces : undefined;
  const committedSpaceSnapshot = useRef(spaceSnapshot);
  useLayoutEffect(() => {
    committedSpaceSnapshot.current = spaceSnapshot;
  }, [spaceSnapshot]);
  const [updates, setUpdates] = useState<{
    initial: FrameData["counts"];
    counts: FrameData["counts"];
  }>();
  const [changes, setChanges] = useState<{
    key: string;
    initial: FrameData["spaces"];
    spaces: ReadonlyMap<string, { changed: boolean; seq: number }>;
  }>();
  const currentChanges =
    changes?.key === countsKey && changes.initial === spaceSnapshot
      ? changes.spaces
      : undefined;
  if (changes && !currentChanges) setChanges(undefined);
  const currentUpdates =
    updates && updates.initial === frame.counts ? updates : undefined;
  const counts = currentUpdates?.counts ?? frame.counts;
  const hasRootAppearance = frame.rootAppearance !== undefined;
  const rootTheme = frame.rootAppearance?.theme;
  const rootMotion = frame.rootAppearance?.motion;
  const rootText = frame.rootAppearance?.text;
  const rootUnderlineLinks = frame.rootAppearance?.underline_links;
  useLayoutEffect(() => {
    if (!hasRootAppearance) return;
    applyRootAppearance(document.documentElement, {
      theme: rootTheme,
      motion: rootMotion,
      text: rootText,
      underline_links: rootUnderlineLinks,
    });
  }, [hasRootAppearance, rootTheme, rootMotion, rootText, rootUnderlineLinks]);
  const [singleKeyShortcuts, showSingleKeyShortcuts] = useOptimistic(
    frame.singleKeyShortcuts,
  );
  const [registeredView, setRegisteredView] = useState<LiveOutlinePage>();
  const [endingSession, setEndingSession] = useState(false);
  const [signOutFailed, setSignOutFailed] = useState(false);
  const [restoring, setRestoring] = useState(
    () => latestNavigation().kept === true,
  );
  const restoringRef = useRef(latestNavigation().kept === true);
  const signingOut = useRef(false);
  const leavingSession = useRef(false);
  const leaveGuards = useRef(new Set<LeaveGuard>());
  const heldDrafts = useRef(new Set<object>());
  const holdDraft = useCallback(() => {
    const draft = {};
    heldDrafts.current.add(draft);
    return () => {
      heldDrafts.current.delete(draft);
    };
  }, []);
  const signInHref = base + routePath("sign_in");
  const isSessionEnding = useCallback(
    () => signingOut.current || leavingSession.current,
    [],
  );
  const hasDraft = useCallback(
    () =>
      heldDrafts.current.size > 0 ||
      leaveGuards.current.size > 0 ||
      hasDraftText(),
    [],
  );
  const {
    current: draftSession,
    held: sessionHold,
    hold,
    resume,
    readGuard,
    checkpoint,
  } = useDraftSession(hasDraft);
  const leaveSignedOut = useCallback(
    (destination: "sign_in" | "reload", keepDraft = true) => {
      if (isSessionEnding()) return false;
      if (keepDraft && hold()) return true;
      signingOut.current = true;
      forgetTypedText();
      flushSync(() => {
        setRegisteredView(undefined);
        setEndingSession(true);
      });
      if (destination === "sign_in") window.location.replace(signInHref);
      else window.location.reload();
      return true;
    },
    [hold, isSessionEnding, signInHref],
  );
  useSignOutListener(basePath, () => {
    leaveSignedOut("sign_in");
  });
  useLayoutEffect(
    () =>
      bindPageReader({
        base,
        reader,
        hasDraft: () => draftSession.current.held === "draft" || hasDraft(),
        readGuard,
        onEnded: (changed) => leaveSignedOut("reload", !changed),
      }),
    [base, reader, draftSession, hasDraft, readGuard, leaveSignedOut],
  );
  useLayoutEffect(() => forgetTypedText, [reader]);
  const [offline, setOffline] = useState<false | "offline" | "away">(false);
  const pageHints = useRef<PageHintListener>(undefined);
  const registerPageHints = useCallback((listener: PageHintListener) => {
    pageHints.current = listener;
    return () => {
      if (pageHints.current === listener) pageHints.current = undefined;
    };
  }, []);
  // Leaving for a page the server can't send ends on the browser's error page, so ask first.
  const askServer = useCallback(
    async (url: URL, signal?: AbortSignal) => {
      if (signal?.aborted || isSessionEnding()) return undefined;
      const { isCurrent, held } = checkpoint();
      if (held && url.searchParams.has("namespace")) return undefined;
      const response = await fetch(url, { signal }).catch(() => undefined);
      if (signal?.aborted || isSessionEnding() || !isCurrent())
        return undefined;
      if (response?.status === 401) {
        leaveSignedOut(
          "reload",
          !response.headers.has(readerChangedHeader) &&
            response.headers.get("X-Lorebay-Account-Deleted") !== "1",
        );
        return undefined;
      }
      if (held) {
        if (response?.status !== 204) {
          setOffline(response ? "away" : "offline");
          return undefined;
        }
        resume();
      }
      const unanswered =
        !response ||
        isUnansweredStatus(response.status) ||
        (restoringRef.current && response.status === 500);
      const answer = unanswered ? undefined : response;
      // Only an answer made for the server shows it's away; none at all may be the network.
      setOffline(answer ? false : response ? "away" : "offline");
      if (answer) {
        restoringRef.current = false;
        setRestoring(false);
      }
      return answer;
    },
    [checkpoint, isSessionEnding, leaveSignedOut, resume],
  );
  // A refresh also drops the pages Next keeps for Back and Forward, so only a later hint ages one.
  const hinted = useRef(false);
  const reread = useCallback(() => {
    hinted.current = false;
    // Step-up pages revalidate themselves so closed receipts stay visible while revoked access clears.
    if (match?.id === "request_link") {
      window.dispatchEvent(new Event("lorebay:request-link-refresh"));
      return;
    }
    router.refresh();
  }, [match?.id, router]);
  const refreshAfterCheck = useCallback(
    (resync: boolean) => {
      const change = noteChange();
      const listener = pageHints.current;
      void askServer(countsAddress(base, namespaceId, reader)).then(
        (response) => {
          if (!response) return;
          if (resync && response.ok && pageHints.current === listener)
            listener?.onResync();
          refreshPage(reread, change);
        },
      );
    },
    [askServer, base, namespaceId, reader, reread],
  );
  const refresh = useCallback(() => {
    refreshAfterCheck(false);
  }, [refreshAfterCheck]);
  const resyncAndRefresh = useCallback(() => {
    refreshAfterCheck(true);
  }, [refreshAfterCheck]);
  // Losing the network can leave the live stream open for minutes; the browser knows at once.
  useEffect(() => {
    const lost = () => {
      setOffline("offline");
    };
    window.addEventListener("offline", lost);
    window.addEventListener("online", resyncAndRefresh);
    return () => {
      window.removeEventListener("offline", lost);
      window.removeEventListener("online", resyncAndRefresh);
    };
  }, [resyncAndRefresh]);
  const isOffline = offline !== false;
  const retrySession = useSessionWatch({
    enabled: !endingSession,
    watchPopstate: true,
    shouldRetry: isOffline,
    checkOnMount: restoring,
    stopped: () => signingOut.current || leavingSession.current,
    onHide: () => {
      restoringRef.current = true;
      flushSync(() => {
        setRestoring(true);
      });
    },
    onReplace: () => hold(true),
    onLook: async (signal, fromRetry) => {
      const change = noteChange();
      const answer = await askServer(sessionAddress(base, reader), signal);
      if (signal.aborted || signingOut.current || leavingSession.current)
        return false;
      if (answer) {
        if (fromRetry) {
          if (pageHints.current) resyncAndRefresh();
          else refreshPage(reread, change);
        }
        return true;
      }
      return false;
    },
  });
  const [pageNotices, setPageNotices] = useState(0);
  const countNotice = useCallback(() => {
    setPageNotices((count) => count + 1);
    return () => {
      setPageNotices((count) => count - 1);
    };
  }, []);
  const [singleKeyShortcutsRefused, setSingleKeyShortcutsRefused] =
    useState(false);
  const drawnNamespace = useRef<string | undefined>(undefined);
  const leavingNamespace = useRef<string | undefined>(undefined);
  const pendingPost = useRef<Promise<void>>(Promise.resolve());
  const pendingNavigation = useRef<() => void>(undefined);
  const [following, setFollowing] = useState(0);
  const [moving, startMove] = useTransition();
  const [heldMoves, setHeldMoves] = useState(0);
  const [watchedSpace, setWatchedSpace] = useState<string>();
  const watchSpace = useCallback((id: string) => {
    setWatchedSpace(id);
    return () => {
      setWatchedSpace((current) => (current === id ? undefined : current));
    };
  }, []);
  const registerLeaveGuard = useCallback((guard: LeaveGuard) => {
    leaveGuards.current.add(guard);
    return () => {
      leaveGuards.current.delete(guard);
    };
  }, []);
  const holdMove = useCallback(() => {
    setHeldMoves((count) => count + 1);
    let active = true;
    return () => {
      if (!active) return;
      active = false;
      setHeldMoves((count) => count - 1);
    };
  }, []);
  // The stream outlives a navigation, so the new page can have been read before a hint arrives.
  const drawn = useRef(latestNavigation());
  type Shows = (page: typeof entry, at: typeof match) => boolean;
  // Keyed by hint, since a navigation that keeps the path never draws a route to clear them.
  const missed = useRef(new Map<string, [during: object, shows: Shows]>());
  const refreshIfMissed = useEffectEvent(() => {
    drawn.current = latestNavigation();
    const stale = [...missed.current.values()].some(
      ([during, shows]) =>
        during === drawn.current &&
        (shows(entry, match) || shows(panelEntry, panelMatch)),
    );
    missed.current.clear();
    if (stale) resyncAndRefresh();
  });
  useLayoutEffect(() => {
    refreshIfMissed();
    pendingNavigation.current?.();
    pendingNavigation.current = undefined;
    return () => {
      pendingNavigation.current?.();
      pendingNavigation.current = undefined;
    };
  }, [pathname]);
  const currentTenantAddress = base + "/web/current-tenant";
  const draw = useCallback(
    (id: string) => {
      if (signingOut.current) return;
      drawnNamespace.current = id;
      if (leavingNamespace.current && leavingNamespace.current !== id)
        leavingNamespace.current = undefined;
      let active = true;
      if (id !== namespaceId) {
        // The address names the page's namespace, so this never follows another tab's.
        void pendingPost.current.then(() => {
          if (active && !signingOut.current) refresh();
        });
      } else {
        pendingPost.current = pendingPost.current
          .then(async () => {
            if (!active || signingOut.current) return;
            await fetch(currentTenantAddress, {
              method: "POST",
              headers: {
                "Content-Type": "application/json",
                "X-Lorebay-Request": "1",
              },
              body: await Response.json({ id }).text(),
            });
          })
          .catch(() => undefined);
      }

      return () => {
        active = false;
        if (drawnNamespace.current === id) drawnNamespace.current = undefined;
      };
    },
    [currentTenantAddress, namespaceId, refresh],
  );

  const performFollow = useCallback(
    (href: string) => {
      const target = navigationTarget(base, href, window.location.href);
      if (!target) return;
      const destination =
        target.origin === baseOrigin &&
        withinBasePath(target.pathname, basePath)
          ? matchRoute(target.pathname.slice(basePath.length) || "/", pages)
          : null;
      const slug =
        destination?.params.namespace ?? target.searchParams.get("namespace");
      // Without one, the page would open in the namespace another tab drew last.
      if (
        slug === null &&
        destination &&
        (destination.id === "start" ||
          takesNamespaceQuery(destination, pages) ||
          pageRoute(destination.id, pages)?.surface === "short_links")
      )
        target.searchParams.set("namespace", namespace.slug);
      const withinNamespace =
        destination != null &&
        pageRoute(destination.id, pages)?.frame === "shell" &&
        (slug === null || slug === namespace.slug || slug === namespaceId);
      // Next.js also intercepts a push from another space's page, and draws the record as missing.
      // A short link may redirect to such a page, in any space or organization.
      const opensAlone =
        (destination != null &&
          pageRoute(destination.id, pages)?.surface === "short_links") ||
        ((destination?.id === "task" || destination?.id === "file") &&
          destination.params.space !== openSpace);
      // Held from the click, so a field emptied for this navigation can't set off a reload first.
      setFollowing((count) => count + 1);
      const letGo = () => {
        setFollowing((count) => count - 1);
      };
      return pendingPost.current.then(async () => {
        if (
          signingOut.current ||
          (offline &&
            !(await askServer(countsAddress(base, namespaceId, reader))))
        ) {
          letGo();
          return;
        }
        // A page that loads whole stays held, since a reload would cancel the load.
        if (opensAlone || !withinNamespace) {
          whenStayed(letGo);
          window.location.assign(target.href);
          return;
        }
        // Keep the current slug in the address so a router push stays on it and matches the frame.
        if (slug === namespaceId) {
          if (destination.params.namespace === namespaceId) {
            const rest = target.pathname.slice(basePath.length);
            const prefix = `/${namespaceId}`;
            if (rest === prefix || rest.startsWith(`${prefix}/`)) {
              target.pathname = `${basePath}/${namespace.slug}${rest.slice(prefix.length)}`;
            }
          }
          if (target.searchParams.get("namespace") === namespaceId) {
            target.searchParams.set("namespace", namespace.slug);
          }
        }
        const pushOptions =
          destination.id === "agent" || destination.id === "file"
            ? { scroll: false }
            : undefined;
        const push = () => {
          startMove(() => {
            router.push(target.href, pushOptions);
          });
          letGo();
        };
        if (target.pathname === window.location.pathname) {
          push();
          return;
        }
        return new Promise<void>((finish) => {
          pendingNavigation.current?.();
          pendingNavigation.current = finish;
          push();
        });
      });
    },
    [
      base,
      baseOrigin,
      basePath,
      namespace,
      namespaceId,
      openSpace,
      router,
      pages,
      offline,
      askServer,
      reader,
    ],
  );

  const follow = useCallback(
    (href: string) => {
      const target = navigationTarget(base, href, window.location.href);
      if (!target) return;
      const proceed = () => {
        void performFollow(href);
      };
      for (const guard of [...leaveGuards.current]) {
        if (guard(href, proceed)) return;
      }
      return performFollow(href);
    },
    [base, performFollow],
  );

  const countsScope = useRef<CountsScope | null>(null);
  const navigate = useCallback(
    (href: string) => {
      void follow(href);
    },
    [follow],
  );
  useLayoutEffect(() => {
    countsScope.current = {
      id: countsKey,
      latest: 0,
      pending: new Set(),
      full: false,
    };
    return () => {
      countsScope.current = null;
    };
  }, [countsKey, seenState]);

  const drawLiveView = useCallback((page: LiveOutlinePage) => {
    setRegisteredView(page);
    return () => {
      setRegisteredView((current) => (current === page ? undefined : current));
    };
  }, []);
  const livePage =
    !endingSession &&
    !sessionHold &&
    isReleased("live_view", frame.released) &&
    match?.id === "task_live" &&
    registeredView?.reader === reader &&
    registeredView.namespaceId === namespace.id &&
    registeredView.namespace === namespace.slug &&
    registeredView.spaceId === spaceId &&
    registeredView.space === openSpace &&
    registeredView.key === match.params.key
      ? registeredView
      : undefined;
  const live =
    !endingSession && !sessionHold && isReleased("live", frame.released);
  const leaveLostNamespace = useCallback(() => {
    if (signingOut.current || leavingNamespace.current === namespaceId) return;
    leavingNamespace.current = namespaceId;
    const target = new URL(base + routePath("start"));
    target.searchParams.set("lost", namespaceId);
    window.location.assign(
      withPageQuery(
        base,
        target.href,
        new URLSearchParams(window.location.search),
      ),
    );
  }, [base, namespaceId]);
  const onLiveRefused = (signal: AbortSignal) => {
    const scope = countsScope.current;
    const finish = (status: number) => {
      if (
        signal.aborted ||
        countsScope.current !== scope ||
        signingOut.current ||
        leavingSession.current ||
        leavingNamespace.current === namespaceId
      )
        return;
      if (status === 404) leaveLostNamespace();
      else window.location.reload();
    };
    void askServer(countsAddress(base, namespaceId, reader), signal).then(
      (response) => {
        if (response) finish(response.status);
      },
    );
  };
  const webSettings = useWebSettings();
  const liveOutline = useLiveOutline(livePage, {
    base,
    live,
    presence: isReleased("presence", frame.released),
    recheckMs: webSettings.live.recheckMs,
    rows: webSettings.lists.rows,
    onRefused: onLiveRefused,
  });

  const liveSpaceId =
    spaceId ??
    (spaceAddress && kept?.href === spaceAddress && watchedSpace === kept.id
      ? kept.id
      : undefined);
  const liveScope = {
    namespace: live ? namespaceId : "",
    space: liveSpaceId,
    liveView: liveOutline.snapshot.visible ? livePage?.key : undefined,
    switcher,
  };
  useLiveStream(
    liveScope,
    (hint) => {
      const kind = hint.kind === "scope_lost" ? "resync" : hint.kind;
      function showingNamespace() {
        return (
          !signingOut.current &&
          (drawnNamespace.current === undefined ||
            (drawnNamespace.current === namespaceId &&
              leavingNamespace.current !== drawnNamespace.current))
        );
      }
      if (!showingNamespace()) return;
      const consumed = liveOutline.session?.onHint(hint) ?? false;
      if (kind === "open" || (hint.kind === "scope_lost" && consumed)) return;
      hinted.current = true;
      const resync = kind === "resync";
      const reconcileSeen =
        seenState &&
        (resync ||
          ((kind === "feed" || kind === "display") &&
            hint.scopes.some(({ scope }) => scope === "person")));
      const openingFailed = kind === "stream_error";
      const scopes = hint.scopes.filter(
        (scope) =>
          scope.scope !== "switcher" ||
          (scope.at !== undefined && switcher[scope.at] !== undefined),
      );
      if (!openingFailed && !resync && !reconcileSeen && scopes.length === 0)
        return;
      const hintedSpaces =
        seenState && kind === "feed"
          ? scopes.flatMap((scope) => {
              const id =
                scope.scope === "switcher" && scope.at !== undefined
                  ? switcher[scope.at]
                  : undefined;
              return id === undefined ? [] : [id];
            })
          : [];
      const accessChanged = kind === "access" || openingFailed;
      if (
        match?.id === "request_link" &&
        (kind === "access" || hint.kind === "scope_lost")
      ) {
        window.location.reload();
        return;
      }
      const recheckNamespace =
        accessChanged ||
        resync ||
        (kind === "inbox" && scopes.some(({ scope }) => scope === "person"));
      const shows = (
        hint: HintKind,
        shown: PageRouteEntry | undefined,
        shownMatch: typeof match,
      ) =>
        shown?.hints.includes(hint) === true &&
        scopes.some(
          (scope) =>
            scope.scope !== "switcher" ||
            (shownMatch !== null &&
              (!isRouteId(shownMatch.id) ||
                structuralSwitcherHints[shownMatch.id]?.includes(hint) ===
                  true)),
        );
      const during = latestNavigation();
      if (during !== drawn.current)
        missed.current.set(JSON.stringify([kind, scopes]), [
          during,
          (page, at) => resync || accessChanged || shows(kind, page, at),
        ]);
      const panelShowsHint =
        !openingFailed && !resync && shows(kind, panelEntry, panelMatch);
      const mainPageRefresh =
        !openingFailed &&
        !resync &&
        !consumed &&
        (pageHints.current?.onHint({ kind, scopes }) ??
          shows(kind, entry, match));
      const pageShowsHint = mainPageRefresh || panelShowsHint;
      // The space layout reads access and archive state separately from the outline.
      const spaceLayoutResync =
        resync &&
        (hint.scopes.length === 0 ||
          scopes.some(({ scope }) => scope === "space" || scope === "tenant"));
      const refreshAfterCounts =
        spaceLayoutResync ||
        ((!consumed || panelOpen) &&
          (accessChanged || resync || reconcileSeen)) ||
        pageShowsHint ||
        (!openingFailed && !resync && shellMetadataHints.has(kind));
      if (!recheckNamespace && !reconcileSeen && hintedSpaces.length === 0) {
        if (pageShowsHint || (kind === "display" && frame.multipleLanguages)) {
          refresh();
          return;
        }
        if (!shellHints.has(kind)) return;
      }

      const url = countsAddress(base, namespaceId, reader);
      const active = countsScope.current;
      if (!active || active.id !== countsKey) return;
      const listener = pageHints.current;
      const readNumber = ++active.latest;
      const change = noteChange();
      for (const id of hintedSpaces) active.pending.add(id);
      if (
        reconcileSeen ||
        hintedSpaces.length === 0 ||
        active.pending.size > 100
      )
        active.full = true;
      if (!active.full)
        url.searchParams.set("spaces", [...active.pending].join(","));
      function stillActive() {
        return countsScope.current === active && showingNamespace();
      }
      function finish(canRead: boolean) {
        if (!stillActive() || !refreshAfterCounts) return;
        if (
          canRead &&
          (resync || accessChanged) &&
          pageHints.current === listener
        )
          listener?.onResync();
        refreshPage(reread, change);
      }

      void askServer(url)
        .then(async (response) => {
          if (!stillActive()) return;
          if (!response) return;
          if (response.status === 404) {
            liveOutline.session?.stop();
            leaveLostNamespace();
            return;
          }

          if (response.ok) {
            const answer: unknown = await response.json();
            const parsed = countsSchema.safeParse(answer);
            if (parsed.success && stillActive()) {
              const { changedSpaces, checkedSpaces, ...counts } = parsed.data;
              if (
                changedSpaces &&
                spaceSnapshot &&
                committedSpaceSnapshot.current === spaceSnapshot
              ) {
                const changed = new Set(changedSpaces);
                setChanges((previous) => {
                  const spaces = new Map(
                    previous?.key === countsKey &&
                      previous.initial === spaceSnapshot
                      ? previous.spaces
                      : undefined,
                  );
                  const checked =
                    checkedSpaces ??
                    new Set([
                      ...spaceSnapshot.map(({ id }) => id),
                      ...spaces.keys(),
                      ...changed,
                    ]);
                  for (const id of checked) {
                    if ((spaces.get(id)?.seq ?? 0) < readNumber)
                      spaces.set(id, {
                        changed: changed.has(id),
                        seq: readNumber,
                      });
                  }
                  return { key: countsKey, initial: spaceSnapshot, spaces };
                });
              }
              if (readNumber === active.latest) {
                active.pending.clear();
                active.full = false;
                setUpdates({ initial: frame.counts, counts });
              }
            }
          }
          finish(response.ok);
        })
        // The connection can drop between the status and the body.
        .catch(() => {
          if (!stillActive() || !refreshAfterCounts) return;
          if ((resync || accessChanged) && pageHints.current === listener)
            resyncAndRefresh();
          else refresh();
        });
    },
    basePath,
    reader,
  );

  const streamAddress = liveStreamAddress(liveScope);
  // Pages also change the query through `history`, so each navigation counts once.
  const left = useRef<[address: string, navigation: object]>(undefined);
  const query = useSearchParams().toString();
  const rereadKeptPage = useEffectEvent(() => {
    const [address, counted] = left.current ?? [];
    const arrived = latestNavigation();
    left.current = [streamAddress, arrived];
    // A new stream rereads by itself; one that stayed already sent what a kept page lacks.
    const returned = arrived.kept && arrived !== counted;
    if (live && returned && address === streamAddress && hinted.current)
      resyncAndRefresh();
  });
  useLayoutEffect(() => {
    rereadKeptPage();
  }, [pathname, query, streamAddress]);

  const navigation = {
    released: frame.released,
    multipleLanguages: frame.multipleLanguages,
    restrictedTo: frame.restrictedTo,
    permissions: namespace.permissions,
    namespace: namespace.slug,
    namespaceId,
    spaces: frame.spaces,
    pageRoutes: pages,
  };
  const canCreateSpace =
    !endingSession &&
    namespace.permissions.has("write_content") &&
    allowedRouteHref(
      base,
      navigation,
      routePath("namespace", { namespace: namespace.slug }),
      "namespace",
      { params: { namespace: namespace.slug } },
    ) !== undefined &&
    (!personal || isReleased("personal_spaces", frame.released));
  const createSpace = useCreateSpace({
    namespace: namespace.slug,
    namespaceId,
    organization: frame.namespace.name,
    webBase: base,
    personal,
    canCreate: canCreateSpace,
    takenSlugs: spaceSlugs,
    startMove,
    onNavigate: navigate,
    onCreated: () => {
      setCreatingSpace(false);
    },
  });
  const activeSpace = currentSpace ? match?.params.space : undefined;
  const params: Readonly<Record<string, string>> = activeSpace
    ? { namespace: namespace.slug, space: activeSpace }
    : { namespace: namespace.slug };
  const pageNav = pageNavigation(base, pages, navigation, params, match?.id);
  const spacePageHrefs =
    frame.restrictedTo == null
      ? undefined
      : Object.fromEntries(
          frame.spaces.map((space) => {
            const spaceMatch = matchRoute(
              new URL(space.href).pathname.slice(basePath.length) || "/",
              pages,
            );
            const items =
              spaceMatch?.id === "space"
                ? pageNavigation(
                    base,
                    pages,
                    navigation,
                    spaceMatch.params,
                    match?.id,
                  ).filter(({ id }) =>
                    pageRoute(id, pages)?.path.includes("/[space]"),
                  )
                : [];
            return [
              space.id,
              (items.find(({ current }) => current) ?? items[0])?.href,
            ];
          }),
        );
  const targets =
    frame.hostPages.length && isReleased("search_by_name", frame.released)
      ? pageSearchTargets(base, pages, navigation, params)
      : undefined;
  const personalOff =
    namespace.kind === "personal" &&
    !isReleased("personal_spaces", frame.released);
  const canReachSearchRoute = (route: RouteId) => {
    const found = pageRoute(route, pages);
    return (
      !!found &&
      !(personalOff && route === "namespace") &&
      routeIsVisible(navigation, route) &&
      (typeof found.audience !== "object" ||
        namespace.permissions.has(found.audience.permission))
    );
  };
  const searchScope = {
    namespace: { id: namespaceId, slug: namespace.slug },
    space:
      spaceId && activeSpace ? { id: spaceId, slug: activeSpace } : undefined,
  };
  const recordSearch = useRecordSearch(
    base,
    searchScope,
    canReachSearchRoute,
    onLiveRefused,
  );
  // A role held to some pages keeps to those pages' search.
  const searchesRecords =
    frame.restrictedTo == null &&
    (isReleased("search_by_key", frame.released) ||
      isReleased("search_by_name", frame.released));
  const [searchOpen, setSearchOpen] = useState(false);
  const recentVisits = useRecentVisits(
    base,
    reader,
    searchScope,
    searchesRecords,
    searchOpen,
    canReachSearchRoute,
  );
  const area = pageArea(
    match?.id,
    match?.params.namespace !== undefined,
    entry,
  );
  const section =
    match && isRouteId(match.id) ? spaceSections[match.id] : undefined;
  const activeSection = section ?? undefined;
  const [spaceVisit, setSpaceVisit] = useState<{
    namespace: string;
    id: string;
    section?: SpaceSection;
  }>();
  if (spaceVisit && spaceVisit.namespace !== namespaceId)
    setSpaceVisit(undefined);
  if (
    area === "spaces" &&
    currentSpace &&
    (spaceVisit?.namespace !== namespaceId ||
      spaceVisit.id !== currentSpace.id ||
      spaceVisit.section !== activeSection)
  )
    setSpaceVisit({
      namespace: namespaceId,
      id: currentSpace.id,
      section: activeSection,
    });
  const lastSpace =
    spaceVisit?.namespace === namespaceId ? spaceVisit : undefined;
  const runSignOut = () => {
    if (signingOut.current) return;
    signingOut.current = true;
    setSignOutFailed(false);
    liveOutline.session?.stop();
    setRegisteredView(undefined);
    setEndingSession(true);
    void pendingPost.current.then(async () => {
      const response = await fetch(base + "/web/sign-out", {
        method: "POST",
        headers: { "X-Lorebay-Request": "1" },
      }).catch(() => undefined);
      // Only the handler answers 204; a gateway's page can answer 200 with the cookies kept.
      if (response?.status === 204) {
        announceSignOut(basePath);
        window.location.replace(signInHref);
        return;
      }
      signingOut.current = false;
      setEndingSession(false);
      setSignOutFailed(true);
      setOffline(response ? "away" : "offline");
    });
  };
  // The Members page opens the dialog its address names, so the sidebar loads neither.
  function openOnMembers(spaceId: string, open: "join" | "leave") {
    const space =
      frame.spaces.find(({ id }) => id === spaceId) ??
      (currentSpace?.id === spaceId ? currentSpace : undefined);
    if (!space) return;
    const members = spaceSectionAddress(space.href, "space_members");
    const here = new URL(window.location.href);
    // On Members already, a push would leave Back a step that shows nothing new.
    if (here.pathname === new URL(members, here).pathname) {
      here.searchParams.set("open", open);
      window.history.replaceState(null, "", here);
      return;
    }
    navigate(`${members}?open=${open}`);
  }
  const frameProps: Omit<AppFrameProps, "children"> = {
    ...frame,
    area,
    settingsNamespace: {
      slug: namespace.slug,
      kind: namespace.kind === "org" ? "org" : "personal",
      permissions: namespace.permissions,
    },
    spaceId,
    section,
    pageNav,
    spacePageHrefs,
    pageRoutes: pages,
    pageKey: `${namespaceId}:${path}`,
    hostPage: match !== null && !isRouteId(match.id),
    filteredPageSearch: targets !== undefined && targets.length > 0,
    searchGroups: targets
      ? [{ id: "pages", label: t("web.shell.frame.pages"), items: targets }]
      : searchesRecords
        ? []
        : undefined,
    onSearchSelect:
      targets || searchesRecords
        ? (item) => {
            const href =
              recordSearch.hrefs.get(item.id) ??
              recentVisits.hrefs.get(item.id) ??
              targets?.find((target) => target.id === item.id)?.href;
            if (href) void follow(href);
          }
        : undefined,
    ...(searchesRecords && {
      searchRecent: recentVisits.items,
      onSearchOpenChange: setSearchOpen,
      onSearchQuery: recordSearch.onQueryChange,
      searchFound: recordSearch.found,
      searchPending: recordSearch.pending,
      searchFailed: recordSearch.failed,
      onSearchRetry: recordSearch.retry,
    }),
    counts,
    spaces: frame.spaces.map((space) => ({
      ...space,
      waiting: counts.spaces[space.id] ?? 0,
      changed: currentChanges?.get(space.id)?.changed ?? space.changed,
    })),
    rail,
    spacePageLayout: section === "members" || section === "knowledge",
    singleKeyShortcuts,
    singleKeyShortcutsRefused,
    onSingleKeyShortcutsChange: (on) => {
      setSingleKeyShortcutsRefused(false);
      startTransition(async () => {
        showSingleKeyShortcuts(on);
        const result = await saveShortcuts(on).catch((): ActionResult => ({
          ok: false,
          code: "unavailable",
        }));
        // Read here, not by the action: a page its answer carried could be cut and lost.
        if (result.ok) refreshPage(reread);
        else setSingleKeyShortcutsRefused(true);
      });
    },
    hideDesktopHeader: true,
    phonePage:
      match?.id === "task" ||
      match?.id === "file" ||
      match?.id === "task_live" ||
      match?.id === "goal" ||
      match?.id === "goal_live" ||
      match?.id === "goal_history" ||
      match?.id === "request_link" ||
      match?.id === "my_agents" ||
      match?.id === "agent" ||
      section === "knowledge"
        ? "full"
        : undefined,
    scrollPhoneWorkspace: true,
    onCreateSpace: canCreateSpace
      ? () => {
          createSpace.reset();
          setCreatingSpace(true);
        }
      : undefined,
    frameDialogs: (
      <>
        {frame.frameDialogs}
        {canCreateSpace && (
          <SpaceCreateDialog
            open={creatingSpace}
            phone={phone}
            navigation={navigation}
            namespace={namespace.slug}
            webBase={base}
            organization={frame.namespace.name}
            personal={personal}
            pending={createSpace.pending}
            refusal={createSpace.refusal}
            takenSlugs={createSpace.takenSlugs}
            onClose={() => {
              setCreatingSpace(false);
            }}
            onCreate={(draft) => {
              void createSpace.handleCreate(draft);
            }}
          />
        )}
      </>
    ),
    onNavigate: navigate,
    onSignOut: runSignOut,
    onOpenSpaceJoinPrompt: (id) => {
      if (routeIsVisible(navigation, "my_agents")) {
        const agentsHref = basedRouteHref(base, "my_agents");
        if (agentsHref) {
          navigate(connectToolAddress(agentsHref, namespace.slug, id));
          return;
        }
      }
      openOnMembers(id, "join");
    },
    onLeaveSpace: personal
      ? undefined
      : (id) => {
          openOnMembers(id, "leave");
        },
  };
  const leave = useCallback(() => {
    const id = drawnNamespace.current;
    leavingNamespace.current = id;
    return () => {
      if (leavingNamespace.current === id) leavingNamespace.current = undefined;
    };
  }, []);
  const leaveSession = useCallback(() => {
    leavingSession.current = true;
    return () => {
      leavingSession.current = false;
    };
  }, []);
  const scope = settingsRouteScope(entry);
  const [deletedBanner, setDeletedBanner] = useState(
    deleted ? { ...deleted, path } : undefined,
  );
  const [seenDeletedId, setSeenDeletedId] = useState(deleted?.id);
  if (deleted && deleted.id !== seenDeletedId) {
    setSeenDeletedId(deleted.id);
    setDeletedBanner({ ...deleted, path });
  } else if (deletedBanner && deletedBanner.path !== path) {
    setDeletedBanner(undefined);
  }
  const clearedDeletedId = useRef<string>(undefined);
  useEffect(() => {
    if (!deleted || !clearDeleted || clearedDeletedId.current === deleted.id)
      return;
    clearedDeletedId.current = deleted.id;
    void clearDeleted(deleted.id).catch(() => undefined);
  }, [deleted, clearDeleted]);
  const pageBanner = (
    <>
      {deletedBanner && <DeletedBanner name={deletedBanner.name} />}
      {signOutFailed && (
        <SignOutFailedNotice
          onRetry={runSignOut}
          onDismiss={() => {
            setSignOutFailed(false);
          }}
        />
      )}
      {offline && pageNotices === 0 && (
        <CountOfflineNotice value={null}>
          <OfflineNotice onRetry={resyncAndRefresh} />
        </CountOfflineNotice>
      )}
      {scope === "person" ? personalBanner : namespaceBanner}
    </>
  );
  const content = (
    <>
      <CurrentLiveView.Provider
        value={{
          draw: drawLiveView,
          reader,
          endingSession,
          page: livePage,
          outline: liveOutline,
        }}
      >
        <CurrentPageHints.Provider value={registerPageHints}>
          {children}
        </CurrentPageHints.Provider>
      </CurrentLiveView.Provider>
      <noscript>
        <SignOutForm action={signOut} />
      </noscript>
    </>
  );
  const shell = (
    <CurrentNamespace.Provider value={draw}>
      <CurrentSpace.Provider value={drawSpace}>
        <FrameSpaceScope.Provider value={currentSpace}>
          <FrameWebBase.Provider value={base}>
            <FrameContext
              value={{
                frame: frameProps,
                reader,
                pageBanner: scope ? pageBanner : undefined,
                path: routedPath,
                scope,
                lastSpace,
                navigate: follow,
                leave,
                leaveSession,
              }}
            >
              <CountOfflineNotice value={countNotice}>
                <FrameOfflineRetry value={offline ? resyncAndRefresh : null}>
                  <AgentPanel panel={panel}>
                    {scope ? (
                      content
                    ) : (
                      <AppFrame {...frameProps}>
                        {pageBanner}
                        {content}
                      </AppFrame>
                    )}
                  </AgentPanel>
                </FrameOfflineRetry>
              </CountOfflineNotice>
            </FrameContext>
          </FrameWebBase.Provider>
        </FrameSpaceScope.Provider>
      </CurrentSpace.Provider>
    </CurrentNamespace.Provider>
  );
  if (endingSession) return null;
  return (
    <>
      {(restoring || sessionHold === "checking") && offline ? (
        <AddressStateView
          state={offline === "away" ? "error" : "offline"}
          outside="standalone"
          onRetry={retrySession}
        />
      ) : sessionHold === "checking" ? (
        <AddressStateView state="loading" />
      ) : null}
      {sessionHold === "draft" && <SignedOutDraft href={signInHref} />}
      <Activity mode={restoring || sessionHold ? "hidden" : "visible"}>
        <PageRoutesContext.Provider value={pages}>
          <AppNavigateScope.Provider value={navigate}>
            <AppRefreshScope.Provider value={refresh}>
              <OutcomeRefresh.Provider value={refresh}>
                <StartMove value={startMove}>
                  <WatchLiveSpace value={watchSpace}>
                    <RegisterLeaveGuard value={registerLeaveGuard}>
                      <HoldMove value={holdMove}>
                        <MoveHeld
                          value={
                            offline !== false ||
                            following > 0 ||
                            moving ||
                            heldMoves > 0
                          }
                        >
                          <DropMovedNotice />
                          <HoldDraft value={holdDraft}>
                            <ServerAway value={offline === "away"}>
                              <KeptDraftOwner
                                value={`${reader}:${namespaceId}`}
                              >
                                {shell}
                              </KeptDraftOwner>
                            </ServerAway>
                          </HoldDraft>
                        </MoveHeld>
                      </HoldMove>
                    </RegisterLeaveGuard>
                  </WatchLiveSpace>
                </StartMove>
              </OutcomeRefresh.Provider>
            </AppRefreshScope.Provider>
          </AppNavigateScope.Provider>
        </PageRoutesContext.Provider>
      </Activity>
    </>
  );
}
