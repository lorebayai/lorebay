import { recentWork } from "../story-data/work-examples";
import { scenarioPeople } from "../story-data/scenario-cast";
import { longForecast } from "../story-data/task-list-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Bell,
  BookOpen,
  Bot,
  Coins,
  FileText,
  Flag,
  House,
  Inbox,
  Layers,
  Link,
  ListTodo,
  Newspaper,
  Search,
  User,
  Tag as TagIcon,
  Target,
  UserRound,
  Users,
  Wrench,
} from "lucide-react";
import { useRef, useState } from "react";
import { AppShell, type AppShellItem } from "../../blocks/shell/app-shell";
import { NamespaceMenuStory } from "../../blocks/shell/app-shell/namespace-menu-story";
import { UserMenu } from "../../blocks/shell/user-menu";
import { userMenuLabels } from "../../blocks/shell/user-menu/user-menu.examples";
import { Breadcrumb } from "../../patterns/breadcrumb";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import {
  CommandPalette,
  type CommandPaletteGroup,
  type CommandPaletteItem,
} from "../../primitives/command-palette";
import { IconButton } from "../../primitives/icon-button";
import { Tag } from "../../primitives/tag";
import { Tile, type TileProps } from "../../primitives/tile";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastRegion,
  ToastTitle,
} from "../../primitives/toast";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { HarnessLogo } from "../agents/harness-logo";
import { StatusLabel, type StatusState } from "../shared/status-label";
import { ManualCopy } from "../shared/manual-copy";
import manualCopyStyles from "./manual-copy-stories.module.css";
import {
  exampleAgentJoinPrompt,
  exampleJoinCodes,
} from "../story-data/agent-join-prompt";
import { member, space, world } from "../story-data/world";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import { cx } from "../../styles/cx";
import styles from "./command-palette-stories.module.css";
import phoneStyles from "./interactive-phone-stories.module.css";

const tenant = world.org.name;
const spaces = [...world.spaces, ...world.archivedSpaces];
const spaceName = (id: string) =>
  spaces.find((space) => space.id === id)?.name ?? "";
const current = (space: string) => space === "research";
const spaceIcons = { wrench: Wrench, coins: Coins, tag: TagIcon, flag: Flag };
const tint = (value: number) => `tint-${String(value)}` as TileProps["tone"];

type StoryItem = CommandPaletteItem & { destination?: string[] };
const recent: StoryItem[] = [
  {
    id: "recent-goal",
    icon: Target,
    title: recentWork.goal.name,
    description: `Goal in ${recentWork.goalSpace.name} · updated 2h ago`,
    destination: [recentWork.goalSpace.name, "Goals", recentWork.goal.name],
  },
  {
    id: "recent-space",
    icon: Wrench,
    title: recentWork.space.name,
    description: `Space · ${String(recentWork.space.people)} people, ${String(recentWork.space.agents)} ${recentWork.space.agents === 1 ? "agent" : "agents"}`,
    destination: [recentWork.space.name, "Overview"],
  },
  {
    id: "recent-request",
    icon: Inbox,
    title: recentWork.requestTitle,
    description: `${recentWork.request.agent} asks you · ${recentWork.request.age} ago`,
    destination: ["Inbox", recentWork.requestTitle],
  },
];

const tasks = [
  ...world.tasks.map((task) => ({ ...task, archived: false })),
  ...world.olderTasks.map((task) => ({ ...task, archived: false, now: "" })),
  ...world.archivedSpaces.flatMap((space) =>
    space.tasks.map((task) => ({
      ...task,
      space: space.id,
      archived: true,
      now: "",
      age: "",
      agent: "",
      state: undefined,
    })),
  ),
];

function taskItems(named: boolean): StoryItem[] {
  return tasks.map((task) => {
    const name = spaceName(task.space);
    const state = task.state?.toLowerCase() as StatusState<"task"> | undefined;
    const first = /Waiting on (\w+)/.exec(task.now)?.[1];
    const who = world.people.find(
      (person) => person.name.split(" ")[0] === first,
    )?.name;
    return {
      id: `task-${task.space}-${task.key}`,
      title: task.title,
      key: task.key,
      icon: ListTodo,
      archived: task.archived,
      current: current(task.space),
      description: named
        ? task.agent || "Task"
        : `Task in ${name}${task.agent ? ` · ${task.agent}` : ""}`,
      trailing: named ? (
        <Tag truncate={false}>{name}</Tag>
      ) : (
        state && (
          <StatusLabel object="task" state={state} who={who} since={task.age} />
        )
      ),
      destination: [name, "Tasks", `${task.key} ${task.title}`],
    };
  });
}

function fileItem(file: {
  name: string;
  kind: string;
  size: string;
  space: string;
}): StoryItem {
  const { space } = file;
  const name = spaceName(space);
  return {
    id: `file-${file.name}`,
    title: file.name,
    icon: FileText,
    description: `${file.kind} · ${file.size}`,
    current: current(space),
    trailing: <Tag truncate={false}>{name}</Tag>,
    destination: [name, "Files", file.name],
  };
}

function namedGroups(worst: boolean): CommandPaletteGroup[] {
  const goals: StoryItem[] = world.goals.map((goal) => {
    const owner =
      worst && goal.name === "Vendor payments"
        ? scenarioPeople.maximiliana.name
        : goal.owner;
    return {
      id: `goal-${goal.space}-${goal.key}`,
      title: goal.name,
      key: goal.key,
      icon: Target,
      description: `${owner} · due ${goal.due}`,
      current: current(goal.space),
      trailing: <Tag truncate={false}>{spaceName(goal.space)}</Tag>,
      destination: [spaceName(goal.space), "Goals", goal.name],
    };
  });
  const files = world.files.map(fileItem);
  if (worst) {
    files.push(
      fileItem({
        ...longForecast,
        kind: "PDF",
      }),
    );
  }

  const data: [string, StoryItem[]][] = [
    [
      "Spaces",
      spaces.map((space) => ({
        id: space.id,
        title: space.name,
        archived: "archived" in space,
        leading: (
          <Tile
            size="md"
            tone={tint(space.tint)}
            icon={spaceIcons[space.icon as keyof typeof spaceIcons]}
          />
        ),
        description:
          "archived" in space
            ? `Space · archived ${space.archived}`
            : `Space · ${String(space.people)} people, ${String(space.agents)} agents`,
        destination: [space.name, "Overview"],
      })),
    ],
    ["Goals", goals],
    ["Tasks", taskItems(true)],
    [
      "Knowledge",
      world.knowledge.map((entry) => ({
        id: `knowledge-${entry.title}`,
        title: entry.title,
        icon: BookOpen,
        description: `${entry.by} · updated ${entry.updated}${/^\d/.test(entry.updated) ? " ago" : ""}`,
        current: current(entry.space),
        trailing: <Tag truncate={false}>{spaceName(entry.space)}</Tag>,
        destination: [spaceName(entry.space), "Knowledge", entry.title],
      })),
    ],
    ["Files", files],
    [
      "People",
      world.people.map((person) => ({
        id: `person-${person.id}`,
        title: person.name,
        description: member(person.id)?.role,
        leading: (
          <Avatar size="md" aria-hidden="true">
            <AvatarFallback>{person.initial}</AvatarFallback>
          </Avatar>
        ),
        destination: [`${tenant} settings`, "Members", person.name],
      })),
    ],
    [
      "Agents",
      world.agents
        .filter((agent) => agent.sponsor === world.me.person)
        .map((agent) => ({
          id: agent.id,
          title: agent.name,
          leading: (
            <Tile
              size="md"
              tone={tint(agent.tint)}
              letter={agent.name[0] ?? ""}
            />
          ),
          titleEnd: (
            <HarnessLogo
              harness={agent.harness}
              presentation="nested"
              size="row"
            />
          ),
          description: "Your agent",
          current: current(agent.space),
          trailing: <Tag truncate={false}>{spaceName(agent.space)}</Tag>,
          destination: ["Agents", agent.name],
        })),
    ],
    [
      "Settings",
      [
        {
          id: "profile",
          title: "Profile",
          icon: UserRound,
          description: "Settings",
          destination: ["Settings", "Profile"],
        },
        {
          id: "notifications",
          title: "Notifications",
          icon: Bell,
          description: "Settings",
          destination: ["Settings", "Notifications"],
        },
        {
          id: "members",
          title: "Members",
          icon: Users,
          description: `${tenant} settings`,
          keywords: [`${tenant} settings Members`],
          destination: [`${tenant} settings`, "Members"],
        },
      ],
    ],
    [
      "Commands",
      [
        {
          id: "join-prompt",
          title: "Copy the join prompt",
          description: "For Customer research",
          icon: Link,
        },
      ],
    ],
  ];

  return data.map(([label, items]) => ({
    id: label.toLowerCase(),
    label,
    items,
    commands: label === "Commands",
  }));
}

const railItems = [
  { id: "home", label: "Home", icon: House },
  { id: "search", label: "Search", icon: Search },
  { id: "inbox", label: "Inbox", icon: Inbox },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers },
  { id: "agents", label: "Agents", icon: Bot },
];

function PaletteComposition({
  mode = "key",
  query = "",
  phone = false,
  worst = false,
}: {
  mode?: "key" | "named";
  query?: string;
  phone?: boolean;
  worst?: boolean;
}) {
  const [open, setOpen] = useState(true);
  const railOrigin = useRef<HTMLElement>(null);
  const railFocusFrame = useRef<number>(undefined);
  const [destination, setDestination] = useState(["Home"]);
  const [toaster] = useState(createToaster);
  const [manualPrompt, setManualPrompt] = useState<string>();
  const copyAttempt = useRef(0);
  function select(item: StoryItem) {
    if (item.id === "join-prompt") {
      const research = space("research");
      if (!research) throw new Error("The join prompt needs a sample space.");
      const prompt = exampleAgentJoinPrompt(
        { name: research.name, slug: research.id },
        world.org,
        exampleJoinCodes.research,
      );
      const attempt = ++copyAttempt.current;
      setManualPrompt(undefined);
      void Promise.resolve()
        .then(() => navigator.clipboard.writeText(prompt))
        .then(
          () => {
            if (attempt === copyAttempt.current)
              toaster("Copied the join prompt for Customer research");
          },
          () => {
            if (attempt !== copyAttempt.current) return;
            if (railFocusFrame.current !== undefined)
              cancelAnimationFrame(railFocusFrame.current);
            toaster("Could not copy the join prompt for Customer research");
            setManualPrompt(prompt);
          },
        );
      return;
    }
    if (item.destination) setDestination(item.destination);
  }

  const area = destination[0] ?? "Home";
  const activeArea = spaces.some(({ name }) => name === area) ? "Spaces" : area;
  const areas: AppShellItem[] = railItems.map((item) => ({
    ...item,
    current: item.label === activeArea,
    count: item.id === "inbox" ? 3 : undefined,
    changed: item.id === "spaces",
    description:
      item.id === "inbox"
        ? "3 waiting on you"
        : item.id === "spaces"
          ? "A space changed"
          : item.id === "search"
            ? "Keyboard shortcuts: Command or Control K, or slash"
            : undefined,
    onClick: ({ currentTarget }) => {
      if (item.id === "search") {
        railOrigin.current = currentTarget;
        setOpen(true);
      } else {
        setDestination([item.label]);
      }
    },
  }));
  const phoneTabs = [
    ...areas.filter(({ id }) =>
      ["home", "inbox", "feed", "spaces"].includes(id),
    ),
    {
      id: "me",
      label: "Me",
      icon: User,
      current: activeArea === "Me" || activeArea === "Agents",
      onClick: () => {
        setDestination(["Me"]);
      },
    },
  ];
  const identity = (compact: boolean) => (
    <NamespaceMenuStory
      name={world.org.name}
      initial={world.org.initial}
      presentation={compact ? "sheet" : "popover"}
    />
  );

  return (
    <>
      <AppShell
        className={cx(
          appShellStage.stage,
          phone ? phoneStyles.frame : styles.shell,
        )}
        areas={areas}
        phoneTabs={phoneTabs}
        namespaceMenu={identity(false)}
        account={
          <UserMenu
            labels={userMenuLabels}
            label={`${world.me.initial}, ${world.me.first}: your account`}
            name={world.me.name}
            initials={world.me.initial}
            email={world.me.email}
            placement="rail"
            railLabel={world.me.first}
          />
        }
        breadcrumb={
          <Breadcrumb
            ancestors={destination.slice(0, -1).map((label) => ({
              label,
              href: `#${encodeURIComponent(label)}`,
            }))}
            current={destination.at(-1) ?? "Home"}
          />
        }
        phoneIdentity={({ compact }) => compact && identity(true)}
        search={({ compact }) => (
          <CommandPalette
            open={open}
            onOpenChange={(next) => {
              setOpen(next);
              const origin = railOrigin.current;
              if (!next && origin) {
                railOrigin.current = null;
                railFocusFrame.current = requestAnimationFrame(() => {
                  railFocusFrame.current = undefined;
                  origin.focus({ preventScroll: true });
                });
              }
            }}
            mode={mode}
            presentation={phone ? "phone" : "desktop"}
            trigger={
              compact ? <IconButton icon={Search} label="Search" /> : undefined
            }
            initialQuery={query}
            placeholder={
              mode === "key"
                ? "Type a key, like T-41"
                : "Search goals, tasks, people and spaces"
            }
            label={phone ? "Search by key" : "Search"}
            recent={recent}
            groups={
              mode === "key"
                ? [{ id: "tasks", items: taskItems(false) }]
                : namedGroups(worst)
            }
            keyHint="Type the whole key, like T-41"
            emptyMessage={`No matches in ${tenant}`}
            sectionSearch={{
              label: "Search tasks in Customer research",
              onSelect: () => {
                setDestination(["Customer research", "Tasks"]);
              },
            }}
            onSelect={select}
          />
        )}
      >
        {({ compact }) => (
          <>
            {compact ? (
              <section className={styles.greeting}>
                <h1>Good morning, {world.me.first}</h1>
                <p>3 wait on you. One goal is off track.</p>
              </section>
            ) : (
              <VisuallyHidden render={<h1 />}>
                {destination.at(-1)}
              </VisuallyHidden>
            )}
            {manualPrompt && (
              <ManualCopy
                className={manualCopyStyles.manualCopy}
                value={manualPrompt}
                label="Join prompt to copy by hand"
              />
            )}
          </>
        )}
      </AppShell>
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
            <ToastClose />
          </Toast>
        )}
      </ToastRegion>
    </>
  );
}

const meta = {
  title: "Product/Compositions/CommandPalette",
  parameters: { layout: "fullscreen" },
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

export const RecentlyVisited: Story = { render: () => <PaletteComposition /> };
export const ExactKey: Story = {
  render: () => <PaletteComposition query="T-41" />,
};
export const ArchivedKey: Story = {
  render: () => <PaletteComposition query="T-12" />,
};
export const IncompleteKey: Story = {
  render: () => <PaletteComposition query="T-4" />,
};
export const NoMatches: Story = {
  render: () => <PaletteComposition query="T-99" />,
};
export const NamedRecentlyVisited: Story = {
  render: () => <PaletteComposition mode="named" />,
};
export const NamedTide: Story = {
  render: () => <PaletteComposition mode="named" query="tide" />,
};
export const NamedVendor: Story = {
  render: () => <PaletteComposition mode="named" query="vendor" />,
};
export const WorstCase: Story = {
  render: () => <PaletteComposition mode="named" query="vendor" worst />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const OpenOnPhone: Story = {
  render: () => <PaletteComposition phone />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
