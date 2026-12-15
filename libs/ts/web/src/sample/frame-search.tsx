import { matchRoute, pageRoute, routePath, routes } from "../routes";
import { pageSearchTargets } from "../routes/page-navigation";
import { sampleBases } from "./ways-in";
import { useSampleMe } from "./me-navigation";
import {
  Activity,
  createContext,
  useContext,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import type { CommandPaletteItem } from "@lorebay/ui/command-palette";
import { world } from "@lorebay/ui/story-data";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { copyText } from "../shell/copy-text";
import { routeIsVisible } from "../shell/route-navigation";
import { ActionDialog } from "../shell/dialog-parts";
import { isReleased } from "../capabilities";
import {
  AppFrame,
  FrameWebBase,
  type AppFrameProps,
  type FramePersonalLinks,
  type FrameSpace,
} from "../shell/app-frame";
import {
  currentSettingsNamespace,
  type SettingsFrameData,
} from "../shell/settings-frame";
import { crewJoinPrompt } from "./crew-join-prompt";
import { withSavedOrder } from "./space-order";
import { addressedTask } from "./space-tasks";
import { useProvidedStorySession } from "./story-session";
import {
  SampleFrameReplaced,
  SampleRouteScope,
  intersectSampleRouteScope,
  type DestinationOrigin,
  packageRouteAddress,
  sampleRouteAddress,
} from "./sample-destination";

import {
  agentItems,
  archived,
  namespaceSetting,
  spaceHref,
  type FrameSearchItem,
  type ScopedGroup,
  type ScopedItem,
} from "./frame-search-data";
export {
  agentSearchItem,
  frameSearchGroups,
  type FrameSearchItem,
} from "./frame-search-data";

type SearchSettings = Pick<SettingsFrameData, "settingsNamespace">;

export const SignedInFrameScope = createContext<
  | (SearchSettings &
      Pick<
        AppFrameProps,
        | "searchGroups"
        | "pageRoutes"
        | "appearance"
        | "namespace"
        | "viewer"
        | "spaces"
        | "accountLinks"
      >)
  | undefined
>(undefined);

export function isFrameSearchItem(
  item: CommandPaletteItem,
): item is FrameSearchItem {
  return "href" in item;
}

function currentNamespaceSettings(
  data: SearchSettings &
    Pick<AppFrameProps, "namespace" | "released" | "restrictedTo">,
) {
  const active = currentSettingsNamespace(data);
  if (!active) return [];
  const label = `${active.name} settings`;
  const available = (
    id: "namespace_settings" | "members" | "audit_log" | "agent_registry",
  ) => {
    const audience = routes[id].audience;
    return (
      isReleased(routes[id].surface, data.released) &&
      (data.restrictedTo == null || data.restrictedTo.includes(id)) &&
      (typeof audience !== "object" ||
        active.permissions.has(audience.permission))
    );
  };
  return (
    [
      ["namespace_settings", label],
      ["members", "Members"],
      ["audit_log", "Audit log"],
      ["agent_registry", "Agents"],
    ] as const
  ).flatMap(([id, title]) =>
    available(id)
      ? [
          namespaceSetting(
            id,
            title,
            routePath(id, { namespace: active.slug }),
            label,
          ),
        ]
      : [],
  );
}

export function scopedStorySearch(
  {
    searchGroups,
    searchRecent,
    viewer,
    namespace,
    spaces,
    spaceId,
    settingsNamespace,
    pageRoutes = routes,
    released,
    restrictedTo,
  }: Omit<
    Pick<
      AppFrameProps,
      | "searchGroups"
      | "searchRecent"
      | "viewer"
      | "namespace"
      | "spaces"
      | "spaceId"
      | "released"
      | "restrictedTo"
      | "pageRoutes"
    >,
    "searchGroups"
  > & { searchGroups?: readonly ScopedGroup[] } & SearchSettings,
  canOpenRecord?: (item: FrameSearchItem) => boolean,
) {
  if (!searchGroups) return { searchGroups, searchRecent: undefined };

  const available = new Set(spaces.map(({ id }) => id));
  const rowanfieldAddress = routePath("namespace", {
    namespace: world.org.slug,
  });
  const rowanfield = namespace.href === rowanfieldAddress;
  const canReadArchives =
    rowanfield && viewer.name === world.me.name && available.size > 0;

  function readable(item: ScopedItem) {
    const target =
      item.href &&
      matchRoute(new URL(item.href, sampleBases.web).pathname, pageRoutes);
    if (
      target &&
      ((pageRoute(target.id, pageRoutes)?.surface !== undefined &&
        !released.has(pageRoute(target.id, pageRoutes)?.surface ?? "")) ||
        (restrictedTo != null && !restrictedTo.includes(target.id)))
    )
      return false;
    if (item.sponsor && item.sponsor !== viewer.name) return false;
    if (canOpenRecord && isFrameSearchItem(item) && !canOpenRecord(item))
      return false;
    if (item.space)
      return (
        rowanfield &&
        (available.has(item.space) ||
          (canReadArchives && archived.has(item.space)))
      );
    return (
      rowanfield ||
      (item.href !== rowanfieldAddress &&
        !item.href?.startsWith(`${rowanfieldAddress}/`))
    );
  }

  function scopeItem(item: ScopedItem) {
    return item.space ? { ...item, current: item.space === spaceId } : item;
  }

  const groups = searchGroups.map((group) => {
    const supplied = new Set(group.items.map(({ id }) => id));
    const candidates = group.ownAgents
      ? [...group.items, ...agentItems.filter(({ id }) => !supplied.has(id))]
      : group.items;
    const items = candidates.filter(readable).map(scopeItem);
    return {
      ...group,
      items: group.namespaceSettings
        ? [
            ...items.filter(({ id }) => !id.startsWith("namespace-setting:")),
            ...currentNamespaceSettings({
              settingsNamespace,
              namespace,
              released,
              restrictedTo,
            }),
          ]
        : items,
    };
  });
  if (pageRoutes !== routes) {
    const slug = matchRoute(
      new URL(namespace.href, sampleBases.web).pathname,
      pageRoutes,
    )?.params.namespace;
    const targets = pageSearchTargets(
      sampleBases.web,
      pageRoutes,
      {
        released,
        restrictedTo,
        namespace: slug,
        spaces,
        permissions: settingsNamespace?.permissions,
      },
      slug ? { namespace: slug } : {},
    );
    groups.push({ id: "host-pages", items: targets });
  }
  const permitted = new Map(
    groups.flatMap(({ items }) =>
      items.map((item) => [item.id, item] as const),
    ),
  );
  return {
    searchGroups: groups,
    searchRecent: searchRecent
      ?.filter((item: ScopedItem) => {
        const current = permitted.get(item.id);
        return (
          current &&
          readable(item) &&
          (!item.href || item.href === current.href)
        );
      })
      .map(scopeItem),
  };
}

type SearchOwner = Parameters<typeof scopedStorySearch>[0] &
  Pick<AppFrameProps, "onNavigate"> &
  Partial<Pick<AppFrameProps, "onSearchSelect">>;

export function withStorySearch<T extends SearchOwner>(
  frame: T,
  openRecord = frame.onNavigate,
  onCopyJoin?: () => void,
) {
  return {
    ...frame,
    ...scopedStorySearch(frame, (item) => {
      if (item.id === "join-prompt" && !onCopyJoin) return false;
      if (item.space && item.archived) return false;
      if (item.section !== "tasks" || !item.space || !item.key) return true;
      return Boolean(
        addressedTask(`${spaceHref(item.space)}/tasks/${item.key}`, {
          name: frame.viewer.name,
          role: "Viewer",
          writable: false,
        }),
      );
    }),
    onSearchSelect: (item: CommandPaletteItem) => {
      if (item.id === "join-prompt") {
        onCopyJoin?.();
      } else if (isFrameSearchItem(item)) {
        (item.id.startsWith("setting:") ? frame.onNavigate : openRecord)(
          item.href,
        );
      } else {
        frame.onSearchSelect?.(item);
      }
    },
  };
}

function withPageCounts(
  scoped: readonly FrameSpace[],
  page: readonly FrameSpace[],
): FrameSpace[] {
  return scoped.map((space) => {
    const counted = page.find(({ id }) => id === space.id);
    return counted?.peopleCount === undefined ||
      counted.agentCount === undefined
      ? space
      : {
          ...space,
          peopleCount: counted.peopleCount,
          agentCount: counted.agentCount,
        };
  });
}

type StoryFrameLinks = Pick<
  AppFrameProps,
  | "namespace"
  | "spaces"
  | "back"
  | "breadcrumb"
  | "accountLinks"
  | "onNavigate"
  | "released"
  | "restrictedTo"
>;

export function mountedStoryFrame<T extends StoryFrameLinks>(
  frame: T,
  webBase: string,
) {
  function mount(href: string) {
    const target = packageRouteAddress(href, {});
    return target ? webBase.replace(/\/+$/u, "") + target.href : href;
  }
  const personal = frame.accountLinks?.personal;
  const mountedPersonal: Partial<FramePersonalLinks> = {};
  if (personal) {
    for (const key of Object.keys(personal) as (keyof FramePersonalLinks)[]) {
      const href = personal[key];
      if (href !== undefined) mountedPersonal[key] = mount(href);
    }
  }
  return {
    ...frame,
    namespace: { ...frame.namespace, href: mount(frame.namespace.href) },
    spaces: frame.spaces.map((space) => ({
      ...space,
      href: mount(space.href),
    })),
    back: frame.back && { ...frame.back, href: mount(frame.back.href) },
    breadcrumb: frame.breadcrumb && {
      ...frame.breadcrumb,
      ancestors: frame.breadcrumb.ancestors.map((crumb) => ({
        ...crumb,
        href: mount(crumb.href),
      })),
    },
    accountLinks: personal && { personal: mountedPersonal },
    onNavigate: (href: string) => {
      const target = sampleRouteAddress(webBase, href, frame);
      if (target) frame.onNavigate(target.href);
    },
  };
}

export function SampleAppFrame({
  signedIn,
  origin,
  openRecord,
  retainHref,
  ...props
}: Omit<AppFrameProps, "onSearchSelect"> &
  Partial<Pick<AppFrameProps, "onSearchSelect">> &
  SearchSettings &
  Pick<Parameters<typeof useSampleMe>[0], "signedIn"> & {
    origin?: DestinationOrigin;
    openRecord?: (href: string) => void;
    retainHref?: string;
  }) {
  const scope = useContext(SignedInFrameScope);
  const webBase = useContext(FrameWebBase);
  const activeRoutes = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    props,
  );
  const spaceOrder = useProvidedStorySession()?.spaceOrder;
  const source = scope
    ? {
        ...props,
        searchGroups: scope.searchGroups,
        appearance: scope.appearance ?? props.appearance,
        spaces: withSavedOrder(
          withPageCounts(scope.spaces, props.spaces),
          spaceOrder,
        ),
        namespace: scope.namespace,
        viewer: scope.viewer,
        accountLinks: scope.accountLinks,
        settingsNamespace: scope.settingsNamespace,
      }
    : { ...props, spaces: withSavedOrder(props.spaces, spaceOrder) };
  const me = useSampleMe(
    { ...source, ...activeRoutes, signedIn },
    { rawFrame: !scope, origin },
  );
  const { frame } = me;
  const settings = me.session.settings;
  const crewPrompt =
    matchRoute(frame.namespace.href)?.params.namespace === world.org.slug &&
    frame.spaces.some(({ id }) => id === "crew") &&
    routeIsVisible(frame, "space") &&
    origin?.access?.availability !== "offline" &&
    !settings?.archived &&
    !settings?.deleted
      ? crewJoinPrompt(settings)
      : undefined;
  const clipboard = useSampleCopy(
    origin?.phone ?? false,
    crewPrompt &&
      [
        frame.namespace.href,
        frame.viewer.email,
        settings?.slug,
        crewPrompt,
      ].join("\n"),
    { title: "Copy the join prompt", label: "Join prompt" },
  );
  function retainLink(href: string) {
    if (href !== retainHref) return false;
    me.openRecord(href);
    return true;
  }
  const navigate = (href: string) => {
    if (retainLink(href)) return;
    if (
      href.includes(routePath("settings")) &&
      href.startsWith("/") &&
      !href.startsWith("//") &&
      !href.startsWith(routePath("settings")) &&
      !frame.spaces.some(({ href: space }) => href.startsWith(space + "/"))
    ) {
      me.openRecord(href);
      return;
    }
    me.navigatePackage(href);
  };
  return (
    <>
      <Activity mode={me.active ? "hidden" : "visible"}>
        <SampleFrameReplaced.Provider value={me.active}>
          {me.linksToMe(
            <AppFrame
              {...mountedStoryFrame(
                withStorySearch(
                  { ...frame, onNavigate: navigate },
                  openRecord ?? me.openRecord,
                  crewPrompt
                    ? () => {
                        void clipboard.copy(crewPrompt);
                      }
                    : undefined,
                ),
                webBase,
              )}
            />,
            retainLink,
          )}
        </SampleFrameReplaced.Provider>
      </Activity>
      {me.active ? me.page : me.record}
      {clipboard.fallback}
    </>
  );
}

export function useSampleCopy(
  phone: boolean,
  scope?: string,
  { title = "Copy this text", label = "Text to copy" } = {},
) {
  const [copyScope, setCopyScope] = useState(scope);
  const [manual, setManual] = useState<string>();
  const current = useRef<object | undefined>(undefined);
  if (copyScope !== scope) {
    setCopyScope(scope);
    setManual(undefined);
  }
  useLayoutEffect(() => {
    current.current = { scope };
    return () => {
      current.current = undefined;
    };
  }, [scope]);
  function copy(value: string) {
    const opening = current.current;
    return copyText(value).then(
      () => opening !== undefined && current.current === opening,
      () => {
        if (opening && current.current === opening) setManual(value);
        return false;
      },
    );
  }
  return {
    copy,
    fallback: manual && copyScope === scope && (
      <ActionDialog
        title={title}
        backLabel="Close"
        phone={phone}
        onClose={() => {
          setManual(undefined);
        }}
      >
        <ManualCopy value={manual} label={label} />
      </ActionDialog>
    ),
  };
}
