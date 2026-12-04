"use client";

import { Button } from "@lorebay/ui/button";
import { usePathname, useRouter } from "next/navigation";
import {
  startTransition,
  useCallback,
  useEffect,
  useLayoutEffect,
  useOptimistic,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { z } from "zod";

import { useLiveStream } from "../../live/live-stream";
import { isReleased } from "../../release";
import {
  isRouteId,
  matchRoute,
  routePath,
  routes,
  type Audience,
  type HintKind,
  type RouteId,
} from "../../routes";
import type { FrameData } from "../../server/frame";
import type { ActionResult } from "../../shell/action-result";
import { AppFrame, type SpaceSection } from "../../shell/app-frame";
import { useAppNavigate } from "../../shell/navigation";
import { UnavailablePage } from "./current-namespace";

const railAreas = {
  home: "home",
  inbox: "inbox",
  feed: "feed",
  my_agents: "agents",
} as const satisfies Partial<Record<RouteId, string>>;

const spaceSections: Partial<Record<RouteId, SpaceSection>> = {
  space: "overview",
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

const shellHints: ReadonlySet<HintKind> = new Set([
  "inbox",
  "requests",
  "spaces",
  "members",
  "display",
  "feed",
]);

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

function pageArea(id: RouteId | undefined, inNamespace: boolean) {
  if (id === "home" || id === "feed" || id === "inbox") return id;
  if (id === "my_agents" || id === "agent") return "agents";
  if (
    id?.startsWith("settings") ||
    id === "namespace_settings" ||
    id === "member" ||
    (id && routes[id].nav === "namespace_settings")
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
  const navigate = useAppNavigate();
  const pathname = usePathname();
  const router = useRouter();
  const match = matchRoute(pathname);
  const entry = match && routes[match.id];
  const base = webBase.replace(/\/+$/u, "");
  const basePath = new URL(base).pathname.replace(/\/+$/u, "");
  const spaceAddress =
    match?.params.namespace && match.params.space
      ? new URL(base + routePath("space", match.params)).href
      : undefined;
  const spaceId =
    spaceAddress && frame.spaces.find(({ href }) => href === spaceAddress)?.id;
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
  const [updates, setUpdates] = useState<{
    initial: FrameData["counts"];
    counts: z.output<typeof countsSchema>;
    changed: ReadonlySet<string>;
  }>();
  const currentUpdates =
    updates && updates.initial === frame.counts ? updates : undefined;
  const counts = currentUpdates?.counts ?? frame.counts;
  const [singleKeyShortcuts, showSingleKeyShortcuts] = useOptimistic(
    frame.singleKeyShortcuts,
  );
  const [singleKeyShortcutsRefused, setSingleKeyShortcutsRefused] =
    useState(false);
  const unavailable = useRef<string | undefined>(undefined);
  const postedNamespace = useRef<string | undefined>(undefined);
  const pendingPost = useRef<Promise<void>>(Promise.resolve());

  const markUnavailable = useCallback((path: string) => {
    unavailable.current = path;
    return () => {
      if (unavailable.current === path) unavailable.current = undefined;
    };
  }, []);
  const currentTenantAddress = base + "/web/current-tenant";
  const namespaceId = namespace.id;
  const matchesSharedPage = match !== null;
  useEffect(() => {
    let active = true;
    if (!matchesSharedPage || unavailable.current === pathname) return;

    pendingPost.current = pendingPost.current
      .then(async () => {
        if (!active || postedNamespace.current === namespaceId) return;
        const response = await fetch(currentTenantAddress, {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            "X-Lorebay-Request": "1",
          },
          body: await Response.json({ id: namespaceId }).text(),
        });
        if (response.ok) postedNamespace.current = namespaceId;
      })
      .catch(() => undefined);

    return () => {
      active = false;
    };
  }, [currentTenantAddress, matchesSharedPage, namespaceId, pathname]);

  const countsScope = useRef<{ id: string; latest: number } | null>(null);
  useLayoutEffect(() => {
    countsScope.current = { id: namespaceId, latest: 0 };
    return () => {
      countsScope.current = null;
    };
  }, [namespaceId, frame.counts]);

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
    (hint) => {
      if (hint.kind === "resync") {
        router.refresh();
        return;
      }
      const openingFailed = hint.kind === "stream_error";
      const accessChanged = hint.kind === "access" || openingFailed;
      const recheckNamespace =
        accessChanged || (hint.kind === "inbox" && hint.scope === "person");
      const pageShowsHint = !openingFailed && entry?.hints.includes(hint.kind);
      const refreshAfterCounts = accessChanged || pageShowsHint;
      if (!recheckNamespace) {
        if (pageShowsHint) {
          router.refresh();
          return;
        }
        if (!shellHints.has(hint.kind)) return;
      }

      const url = new URL(base + "/web/counts");
      url.searchParams.set("namespace", namespace.slug);
      const changed =
        hint.kind === "feed" && hint.scope === "switcher"
          ? switcher[hint.at]
          : undefined;
      const active = countsScope.current;
      if (!active || active.id !== namespace.id) return;
      const readNumber = ++active.latest;
      function stillActive() {
        return countsScope.current === active;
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
            if (parsed.success && stillActive()) {
              setUpdates((previous) => {
                const existing =
                  previous && previous.initial === frame.counts
                    ? previous
                    : undefined;
                const latest = readNumber === active.latest;
                if (!latest && !changed) return previous;
                const dots = new Set(existing?.changed);
                if (changed) dots.add(changed);
                return {
                  initial: frame.counts,
                  counts: latest
                    ? parsed.data
                    : (existing?.counts ?? frame.counts),
                  changed: dots,
                };
              });
            }
          }
          finish();
        })
        .catch(finish);
    },
    basePath,
  );

  return (
    <UnavailablePage.Provider value={markUnavailable}>
      <AppFrame
        {...frame}
        area={pageArea(match?.id, match?.params.namespace !== undefined)}
        spaceId={spaceId}
        section={match ? spaceSections[match.id] : undefined}
        counts={counts}
        spaces={frame.spaces.map((space: FrameData["spaces"][number]) => ({
          ...space,
          waiting: counts.spaces[space.id] ?? 0,
          changed:
            space.changed || currentUpdates?.changed.has(space.id) === true,
        }))}
        rail={rail}
        accountLinks={{
          personal: {
            inbox: rail.includes("inbox") ? routePath("inbox") : undefined,
          },
        }}
        singleKeyShortcuts={singleKeyShortcuts}
        singleKeyShortcutsRefused={singleKeyShortcutsRefused}
        onSingleKeyShortcutsChange={(on: boolean) => {
          setSingleKeyShortcutsRefused(false);
          startTransition(async () => {
            showSingleKeyShortcuts(on);
            const result = await saveShortcuts(on).catch((): ActionResult => ({
              ok: false,
              code: "unavailable",
            }));
            if (!result.ok) setSingleKeyShortcutsRefused(true);
          });
        }}
        hideDesktopHeader
        onNavigate={navigate}
        onSignOut={() => {
          startTransition(async () => {
            await signOut();
          });
        }}
      >
        {children}
        <noscript>
          <form action={signOut}>
            <Button type="submit" variant="ghost">
              Sign out
            </Button>
          </form>
        </noscript>
      </AppFrame>
    </UnavailablePage.Provider>
  );
}
