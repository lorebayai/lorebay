import { matchRoute, routePath, routes } from "../routes";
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
import type { AgentRecord } from "../views/agents/my-agents/model";
import type {
  CommandPaletteGroup,
  CommandPaletteItem,
} from "@lorebay/ui/command-palette";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { world } from "@lorebay/ui/story-data";
import { Tile } from "@lorebay/ui/tile";
import { Link } from "lucide-react";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { copyText } from "../shell/copy-text";
import { ActionDialog } from "../shell/dialog-parts";
import { isReleased } from "../release";
import type { Surface } from "../api/discovery";
import {
  AppFrame,
  FrameWebBase,
  type AppFrameProps,
  type FramePersonalLinks,
  type FrameSpace,
  type SpaceSection,
} from "../shell/app-frame";
import {
  currentSettingsNamespace,
  type SettingsFrameData,
} from "../shell/settings-frame";
import { crewJoinPrompt } from "./crew-join-prompt";
import { sampleFileAddress } from "./file-address";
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

export type FrameSearchItem = CommandPaletteItem & {
  href: string;
  space?: string;
  section?: SpaceSection;
  sponsor?: string;
  detail?: string;
};

type ScopedItem = CommandPaletteItem &
  Partial<Pick<FrameSearchItem, "href" | "space" | "sponsor">>;

type ScopedGroup = CommandPaletteGroup & {
  ownAgents?: boolean;
  namespaceSettings?: boolean;
};

type FrameSearchGroup = Omit<ScopedGroup, "items"> & {
  items: readonly FrameSearchItem[];
};

type SearchSettings = Pick<SettingsFrameData, "settingsNamespace">;

export const SignedInFrameScope = createContext<
  | (SearchSettings &
      Pick<
        AppFrameProps,
        | "searchGroups"
        | "appearance"
        | "namespace"
        | "viewer"
        | "spaces"
        | "accountLinks"
      >)
  | undefined
>(undefined);

const archived = new Set(world.archivedSpaces.map(({ id }) => id));
const spaces = [...world.spaces, ...world.archivedSpaces];
const spaceNames = new Map(spaces.map(({ id, name }) => [id, name]));
const spaceHref = (space: string) =>
  routePath("space", { namespace: world.org.slug, space: space });
const inSpace = (space: string) => ({
  space,
  description: spaceNames.get(space),
  archived: archived.has(space),
});

function keyRecord(
  section: "goals" | "tasks",
  {
    space,
    key,
    title,
    detail,
  }: { space: string; key: string; title: string; detail?: string },
): FrameSearchItem {
  return {
    ...inSpace(space),
    id: `${space}:${key}`,
    href: routePath(section === "goals" ? "goal" : "task", {
      namespace: world.org.slug,
      space,
      key,
    }),
    title,
    key,
    section,
    detail,
  };
}

const tasks = [
  ...world.tasks.map((task) => ({ ...task, detail: task.now })),
  ...world.olderTasks.map((task) => ({ ...task, detail: task.state })),
  ...world.archivedSpaces.flatMap(({ id, tasks }) =>
    tasks.map((task) => ({ ...task, space: id })),
  ),
].map((task) => keyRecord("tasks", task));

const keyGroups: readonly FrameSearchGroup[] = [
  {
    id: "goals",
    label: "Goals",
    items: world.goals.map(({ key, name, space, owner }) =>
      keyRecord("goals", { key, space, title: name, detail: owner }),
    ),
  },
  { id: "tasks", label: "Tasks", items: tasks },
];

const page = (id: string, title: string, href: string): FrameSearchItem => ({
  id,
  title,
  href,
});
const setting = (
  id:
    | "profile"
    | "security"
    | "notifications"
    | "appearance"
    | "tokens"
    | "webhooks",
  title: string,
) => ({
  ...page(`setting:${id}`, title, routePath(`settings_${id}`)),
  description: "Settings",
});
const namespaceSetting = (
  id: string,
  title: string,
  href: string,
  description?: string,
) => ({
  ...page(`namespace-setting:${id}`, title, href),
  description,
});
const organizationSettings = routePath("namespace_settings", {
  namespace: world.org.slug,
});
const rowanfieldSettings = `${world.org.name} settings`;
const defaultNamespaceSettings = [
  namespaceSetting("index", rowanfieldSettings, organizationSettings),
  namespaceSetting(
    "members",
    "Members",
    organizationSettings + "/members",
    rowanfieldSettings,
  ),
];
const agentTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
export function agentSearchItem(
  {
    id,
    name,
    harness,
    tone,
  }: Pick<AgentRecord, "id" | "name" | "harness" | "tone">,
  space?: { id: string; name: string },
): FrameSearchItem {
  return {
    ...page(`agent:${id}`, name, routePath("agent", { name: id })),
    space: space?.id,
    description: space?.name,
    leading: <Tile size="md" tone={tone} letter={name[0] ?? ""} />,
    titleEnd: (
      <HarnessLogo harness={harness} presentation="nested" size="row" />
    ),
  };
}
const agentItems = world.agents.map(
  ({ id, name, harness, tint, space, sponsor }) => ({
    ...agentSearchItem({ id, name, harness, tone: agentTones[tint] }),
    ...inSpace(space),
    sponsor,
  }),
);

const namedGroups: readonly FrameSearchGroup[] = [
  {
    id: "spaces",
    label: "Spaces",
    items: spaces.map(({ id, name }) => ({
      ...page(id, name, spaceHref(id)),
      space: id,
      archived: archived.has(id),
    })),
  },
  ...keyGroups.map((group) =>
    group.id === "tasks"
      ? {
          ...group,
          items: [
            ...group.items,
            ...Object.values(world.searchExamples).map((task) =>
              keyRecord("tasks", task),
            ),
          ],
        }
      : group,
  ),
  {
    id: "knowledge",
    label: "Knowledge",
    items: world.knowledge.map(({ id, title, space, path, by, state }) => ({
      ...inSpace(space),
      id: `${space}:entry:${id}`,
      href: routePath("knowledge", { namespace: world.org.slug, space, path }),
      title,
      section: "knowledge",
      detail: `${state} · ${by}`,
    })),
  },
  {
    id: "files",
    label: "Files",
    items: world.files.map((file) => ({
      ...inSpace(file.space),
      id: `${file.space}:file:${file.id}`,
      href: sampleFileAddress(file),
      title: file.name,
      section: "files",
      detail: `${file.kind} · ${file.size}`,
    })),
  },
  {
    id: "pages",
    label: "Pages",
    items: [
      page("page:home", "Home", routePath("home")),
      page("page:inbox", "Inbox", routePath("inbox")),
      page("page:feed", "Feed", routePath("feed")),
      page(
        "page:spaces",
        "All spaces",
        routePath("namespace", { namespace: world.org.slug }),
      ),
      page("page:agents", "My agents", routePath("my_agents")),
    ],
  },
  {
    id: "settings",
    label: "Settings",
    namespaceSettings: true,
    items: [
      setting("profile", "Profile"),
      setting("security", "Sign-in & security"),
      setting("notifications", "Notifications"),
      setting("appearance", "Appearance"),

      setting("tokens", "Tokens"),
      ...defaultNamespaceSettings,
    ],
  },
  {
    id: "agents",
    label: "Agents",
    items: agentItems,
  },
];

export function frameSearchGroups(
  released: ReadonlySet<Surface> | undefined,
  {
    viewer = world.me.name,
    spaceId = "research",
    namespaceId = world.org.slug,
    allowedSpaces = spaceNames.keys(),
  }: {
    viewer?: string;
    spaceId?: string;
    namespaceId?: string;
    allowedSpaces?: Iterable<string>;
  } = {},
): readonly CommandPaletteGroup[] {
  const allowed = new Set(allowedSpaces);
  const rowanfield = namespaceId === world.org.slug;
  const groups = isReleased("search_by_name", released)
    ? namedGroups
    : keyGroups;
  const scoped: ScopedGroup[] = groups.map((group) => ({
    ...group,
    ownAgents: group.id === "agents",
    items: group.items
      .filter(
        (item) =>
          (!item.space || (rowanfield && allowed.has(item.space))) &&
          (!item.sponsor || item.sponsor === viewer) &&
          (rowanfield ||
            !item.href.startsWith(
              routePath("namespace", { namespace: world.org.slug }),
            )),
      )
      .map((item) => ({ ...item, current: item.space === spaceId })),
  }));
  if (!isReleased("search_by_name", released)) return scoped;

  const joinPrompt: ScopedItem = {
    id: "join-prompt",
    title: "Copy the join prompt",
    description: "For Crew launch",
    icon: Link,
    space: "crew",
  };
  return [
    ...scoped,
    {
      id: "commands",
      label: "Commands",
      commands: true,
      items: [...(rowanfield && allowed.has("crew") ? [joinPrompt] : [])],
    },
  ];
}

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
      item.href && matchRoute(new URL(item.href, sampleBases.web).pathname);
    if (
      target &&
      (!isReleased(routes[target.id].surface, released) ||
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
  onCopyJoin?: (prompt: string) => void,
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
        onCopyJoin?.(crewJoinPrompt());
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
  const [manualPrompt, setManualPrompt] = useState<string>();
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
                  (prompt) => {
                    void copyText(prompt).catch(() => {
                      setManualPrompt(prompt);
                    });
                  },
                ),
                webBase,
              )}
            />,
            retainLink,
          )}
        </SampleFrameReplaced.Provider>
      </Activity>
      {me.active ? me.page : me.record}
      {manualPrompt && (
        <ActionDialog
          title="Copy the join prompt"
          backLabel="Close"
          phone={origin?.phone ?? false}
          onClose={() => {
            setManualPrompt(undefined);
          }}
        >
          <ManualCopy value={manualPrompt} label="Join prompt" />
        </ActionDialog>
      )}
    </>
  );
}

export function useSampleCopy(phone: boolean, scope?: string) {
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
        title="Copy this text"
        backLabel="Close"
        phone={phone}
        onClose={() => {
          setManual(undefined);
        }}
      >
        <ManualCopy value={manual} label="Text to copy" />
      </ActionDialog>
    ),
  };
}
