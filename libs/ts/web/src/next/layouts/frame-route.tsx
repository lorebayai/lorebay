"use client";

import { hasBasePath } from "next/dist/client/has-base-path";
import { removeBasePath } from "next/dist/client/remove-base-path";
import { usePathname, useRouter } from "next/navigation";
import {
  startTransition,
  useCallback,
  useLayoutEffect,
  useMemo,
  useOptimistic,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { z } from "zod";

import { isReleased } from "../../capabilities";
import {
  pageNavigation,
  pageSearchTargets,
} from "../../routes/page-navigation";
import { PageRoutesContext } from "../../shell/page-routes";
import { useLiveStream } from "../../live/live-stream";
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
import type { FrameData } from "../../server/frame";
import type { ActionResult } from "../../shell/action-result";
import {
  AppFrame,
  FrameSpaceScope,
  FrameWebBase,
  type SpaceSection,
} from "../../shell/app-frame";
import { AppNavigateScope } from "../../shell/navigation";
import { SignOutForm } from "../../shell/sign-out-form";
import { CurrentNamespace } from "./current-namespace";

const railAreas = {
  home: "home",
  inbox: "inbox",
  feed: "feed",
  my_agents: "agents",
} as const satisfies Partial<Record<RouteId, string>>;

const spaceSections: Partial<Record<RouteId, SpaceSection>> = {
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
};

const shellMetadataHints: ReadonlySet<HintKind> = new Set([
  "spaces",
  "members",
  "display",
]);

const shellHints: ReadonlySet<HintKind> = new Set([
  "inbox",
  "requests",
  "feed",
  ...shellMetadataHints,
]);

const structuralSwitcherHints: Partial<Record<RouteId, readonly HintKind[]>> = {
  inbox: ["requests", "tasks", "goals", "knowledge", "files"],
  my_agents: ["tasks"],
  agent: ["tasks"],
  agent_registry: ["requests"],
};

const countsSchema = z.object({
  unread: z.number().int().nonnegative(),
  waiting: z.number().int().nonnegative(),
  spaces: z.record(z.string(), z.number().int().nonnegative()),
});

function canOpen(
  audience: Audience,
  permissions: ReadonlySet<string>,
): boolean {
  if (typeof audience === "object") return permissions.has(audience.permission);
  return audience === "any" || audience === "signed_in";
}

function withinBasePath(pathname: string, basePath: string): boolean {
  return pathname === basePath || pathname.startsWith(basePath + "/");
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
  namespace,
  webBase,
  signOut,
  saveShortcuts,
  children,
}: {
  frame: FrameData;
  namespace: { id: string; slug: string; permissions: ReadonlySet<string> };
  webBase: string;
  signOut: () => Promise<never>;
  saveShortcuts: (on: boolean) => Promise<ActionResult>;
  children: ReactNode;
}) {
  const pages = useMemo(
    () => createPageRoutes(frame.hostPages),
    [frame.hostPages],
  );
  const pathname = usePathname();
  const router = useRouter();
  const base = webBase.replace(/\/+$/u, "");
  const { origin: baseOrigin, pathname: basePathname } = new URL(base);
  const basePath = basePathname.replace(/\/+$/u, "");
  const remainingBasePath = hasBasePath(basePath)
    ? removeBasePath(basePath).replace(/\/+$/u, "")
    : basePath;
  const match = matchRoute(
    withinBasePath(pathname, remainingBasePath)
      ? pathname.slice(remainingBasePath.length) || "/"
      : pathname,
    pages,
  );
  const entry = match ? pageRoute(match.id, pages) : undefined;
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
  const currentSpace = spaceAddress
    ? frame.spaces.find(({ href }) => href === spaceAddress)
    : undefined;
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
  const switcherScope = switcher.join(",");
  const namespaceId = namespace.id;
  const [updates, setUpdates] = useState<{
    initial: FrameData["counts"];
    counts: z.output<typeof countsSchema>;
  }>();
  const [changes, setChanges] = useState<{
    namespaceId: string;
    initial: FrameData["spaces"];
    spaces: ReadonlySet<string>;
  }>();
  const currentChanges =
    changes?.namespaceId === namespaceId && changes.initial === frame.spaces
      ? changes
      : undefined;
  if (changes && !currentChanges) setChanges(undefined);
  const currentUpdates =
    updates && updates.initial === frame.counts ? updates : undefined;
  const counts = currentUpdates?.counts ?? frame.counts;
  const [singleKeyShortcuts, showSingleKeyShortcuts] = useOptimistic(
    frame.singleKeyShortcuts,
  );
  const [singleKeyShortcutsRefused, setSingleKeyShortcutsRefused] =
    useState(false);
  const postedNamespace = useRef<string | undefined>(undefined);
  const drawnNamespace = useRef<string | undefined>(undefined);
  const pendingPost = useRef<Promise<void>>(Promise.resolve());
  const signingOut = useRef(false);
  const currentTenantAddress = base + "/web/current-tenant";
  const draw = useCallback(
    (id: string) => {
      if (signingOut.current) return;
      drawnNamespace.current = id;
      let active = true;
      if (id !== namespaceId) {
        void pendingPost.current.then(() => {
          if (active && !signingOut.current) router.refresh();
        });
      } else {
        pendingPost.current = pendingPost.current
          .then(async () => {
            if (!active || signingOut.current || postedNamespace.current === id)
              return;
            const response = await fetch(currentTenantAddress, {
              method: "POST",
              headers: {
                "Content-Type": "application/json",
                "X-Lorebay-Request": "1",
              },
              body: await Response.json({ id }).text(),
            });
            if (response.ok) postedNamespace.current = id;
          })
          .catch(() => undefined);
      }

      return () => {
        active = false;
        if (drawnNamespace.current === id) drawnNamespace.current = undefined;
      };
    },
    [currentTenantAddress, namespaceId, router],
  );

  const follow = useCallback(
    (href: string) => {
      const [path = ""] = href.split(/[?#]/u, 1);
      const pathWithinPackage = path.startsWith("/") && !path.startsWith("//");
      const prefix = withinBasePath(path, basePath) ? baseOrigin : base;
      const target = URL.parse(
        pathWithinPackage ? prefix + href : href,
        window.location.href,
      );
      if (
        !target ||
        (target.protocol !== "https:" && target.protocol !== "http:")
      )
        return;
      const destination =
        target.origin === baseOrigin &&
        withinBasePath(target.pathname, basePath)
          ? matchRoute(target.pathname.slice(basePath.length) || "/", pages)
          : null;
      const slug =
        destination?.params.namespace ?? target.searchParams.get("namespace");
      const withinNamespace =
        destination != null &&
        pageRoute(destination.id, pages)?.frame === "shell" &&
        (slug === null || slug === namespace.slug);
      void pendingPost.current.then(() => {
        if (signingOut.current) return;
        if (withinNamespace) router.push(target.href);
        else window.location.assign(target.href);
      });
    },
    [base, baseOrigin, basePath, namespace.slug, router, pages],
  );

  const countsScope = useRef<{ id: string; latest: number } | null>(null);
  useLayoutEffect(() => {
    countsScope.current = { id: namespaceId, latest: 0 };
    return () => {
      countsScope.current = null;
    };
  }, [namespaceId, frame.counts, pathname, switcherScope]);

  useLiveStream(
    {
      namespace: isReleased("live", frame.released) ? namespace.slug : "",
      space: match?.params.space,
      liveView:
        match?.id === "goal_live" || match?.id === "task_live"
          ? match.params.key
          : undefined,
      switcher,
    },
    frame.spaces,
    (hint) => {
      const { kind } = hint;
      function showingNamespace() {
        return (
          !signingOut.current &&
          (drawnNamespace.current === undefined ||
            drawnNamespace.current === namespaceId)
        );
      }
      if (!showingNamespace()) return;
      if (kind === "resync") {
        router.refresh();
        return;
      }
      const openingFailed = kind === "stream_error";
      const scopes = hint.scopes.filter(
        (scope) =>
          scope.scope !== "switcher" || switcher[scope.at] !== undefined,
      );
      if (!openingFailed && scopes.length === 0) return;
      if (kind === "feed") {
        const changed = scopes.flatMap((scope) => {
          const id =
            scope.scope === "switcher" ? switcher[scope.at] : undefined;
          return id === undefined ? [] : [id];
        });
        if (changed.length)
          setChanges((previous) => ({
            namespaceId,
            initial: frame.spaces,
            spaces: new Set([
              ...(previous?.namespaceId === namespaceId &&
              previous.initial === frame.spaces
                ? previous.spaces
                : []),
              ...changed,
            ]),
          }));
      }
      const accessChanged = kind === "access" || openingFailed;
      const recheckNamespace =
        accessChanged ||
        (kind === "inbox" && scopes.some(({ scope }) => scope === "person"));
      const pageShowsHint =
        !openingFailed &&
        entry?.hints.includes(kind) &&
        scopes.some(
          (scope) =>
            scope.scope !== "switcher" ||
            (match !== null &&
              (!isRouteId(match.id) ||
                structuralSwitcherHints[match.id]?.includes(kind) === true)),
        );
      const refreshAfterCounts =
        accessChanged || pageShowsHint || shellMetadataHints.has(kind);
      if (!recheckNamespace) {
        if (pageShowsHint) {
          router.refresh();
          return;
        }
        if (!shellHints.has(kind)) return;
      }

      const url = new URL(base + "/web/counts");
      url.searchParams.set("namespace", namespace.slug);
      const active = countsScope.current;
      if (!active || active.id !== namespace.id) return;
      const readNumber = ++active.latest;
      function stillActive() {
        return countsScope.current === active && showingNamespace();
      }
      function finish() {
        if (stillActive() && refreshAfterCounts) router.refresh();
      }

      void fetch(url)
        .then(async (response) => {
          if (!stillActive()) return;
          if (response.status === 404) {
            const target = new URL(base + routePath("start"));
            target.searchParams.set("lost", namespace.id);
            window.location.assign(target.href);
            return;
          }

          if (response.ok) {
            const answer: unknown = await response.json();
            const parsed = countsSchema.safeParse(answer);
            if (parsed.success && stillActive() && readNumber === active.latest)
              setUpdates({ initial: frame.counts, counts: parsed.data });
          }
          finish();
        })
        .catch(finish);
    },
    basePath,
  );

  const navigation = {
    released: frame.released,
    restrictedTo: frame.restrictedTo,
    permissions: namespace.permissions,
    namespace: namespace.slug,
    spaces: frame.spaces,
    pageRoutes: pages,
  };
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
  const shell = (
    <CurrentNamespace.Provider value={draw}>
      <FrameWebBase.Provider value={base}>
        <AppFrame
          {...frame}
          area={pageArea(
            match?.id,
            match?.params.namespace !== undefined,
            entry,
          )}
          spaceId={spaceId}
          section={
            match && isRouteId(match.id) ? spaceSections[match.id] : undefined
          }
          pageNav={pageNav}
          spacePageHrefs={spacePageHrefs}
          pageRoutes={pages}
          filteredPageSearch={targets !== undefined && targets.length > 0}
          searchGroups={
            targets
              ? [{ id: "pages", label: "Pages", items: targets }]
              : undefined
          }
          onSearchSelect={
            targets
              ? (item) => {
                  const target = targets.find(
                    (target) => target.id === item.id,
                  );
                  if (target) follow(target.href);
                }
              : undefined
          }
          counts={counts}
          spaces={frame.spaces.map((space: FrameData["spaces"][number]) => ({
            ...space,
            waiting: counts.spaces[space.id] ?? 0,
            changed:
              space.changed || currentChanges?.spaces.has(space.id) === true,
          }))}
          rail={rail}
          singleKeyShortcuts={singleKeyShortcuts}
          singleKeyShortcutsRefused={singleKeyShortcutsRefused}
          onSingleKeyShortcutsChange={(on: boolean) => {
            setSingleKeyShortcutsRefused(false);
            startTransition(async () => {
              showSingleKeyShortcuts(on);
              const result = await saveShortcuts(on).catch(
                (): ActionResult => ({
                  ok: false,
                  code: "unavailable",
                }),
              );
              if (!result.ok) setSingleKeyShortcutsRefused(true);
            });
          }}
          hideDesktopHeader
          onNavigate={follow}
          onSignOut={() => {
            if (signingOut.current) return;
            signingOut.current = true;
            startTransition(async () => {
              await pendingPost.current;
              await signOut();
            });
          }}
        >
          <FrameSpaceScope.Provider value={currentSpace}>
            {children}
          </FrameSpaceScope.Provider>
          <noscript>
            <SignOutForm action={signOut} />
          </noscript>
        </AppFrame>
      </FrameWebBase.Provider>
    </CurrentNamespace.Provider>
  );
  return (
    <PageRoutesContext.Provider value={pages}>
      <AppNavigateScope.Provider value={follow}>
        {shell}
      </AppNavigateScope.Provider>
    </PageRoutesContext.Provider>
  );
}
