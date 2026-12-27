import { routePath } from "../routes";
import { isReleased } from "../capabilities";
import type { SpaceSection } from "../shell/app-frame";
import type { AgentRecord } from "../views/agents/my-agents/model";
import { entryPlace } from "../views/spaces/knowledge/library/model";
import type {
  CommandPaletteGroup,
  CommandPaletteItem,
} from "@lorebay/ui/command-palette";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { world } from "@lorebay/ui/story-data";
import { Tile } from "@lorebay/ui/tile";
import { Link } from "lucide-react";
import { sampleFileAddress } from "./file-address";

export type FrameSearchItem = CommandPaletteItem & {
  href: string;
  space?: string;
  section?: SpaceSection;
  sponsor?: string;
  detail?: string;
};

export type ScopedItem = CommandPaletteItem &
  Partial<Pick<FrameSearchItem, "href" | "space" | "sponsor">>;

export type ScopedGroup = CommandPaletteGroup & {
  ownAgents?: boolean;
  namespaceSettings?: boolean;
};

type FrameSearchGroup = Omit<ScopedGroup, "items"> & {
  items: readonly FrameSearchItem[];
};

export const archived = new Set(world.archivedSpaces.map(({ id }) => id));
const spaces = [...world.spaces, ...world.archivedSpaces];
const spaceNames = new Map(spaces.map(({ id, name }) => [id, name]));
export const spaceHref = (space: string) =>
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
export const namespaceSetting = (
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
      <HarnessLogo
        harness={harness}
        namedBy={name}
        presentation="nested"
        size="row"
      />
    ),
  };
}
export const agentItems = world.agents.map(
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
      description: entryPlace(spaceNames.get(space) ?? space, path),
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
  released: ReadonlySet<string>,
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
