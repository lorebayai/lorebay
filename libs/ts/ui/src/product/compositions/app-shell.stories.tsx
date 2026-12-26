import { recentWork } from "../story-data/work-examples";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ArrowLeft,
  BookOpen,
  Bot,
  Coins,
  Folder,
  House,
  Inbox,
  Layers,
  LayoutDashboard,
  LayoutGrid,
  ListChecks,
  Newspaper,
  Plus,
  Search as SearchIcon,
  SlidersHorizontal,
  Tag,
  Target,
  User,
  Users,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import {
  useLayoutEffect,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import {
  AppShell,
  AppShellScopeSwitcher,
  AppShellSections,
  type AppShellItem,
  type AppShellScope,
} from "../../blocks/shell/app-shell";
import styles from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import { NamespaceMenuStory } from "../../blocks/shell/app-shell/namespace-menu-story";
import { Sidebar } from "../../blocks/shell/sidebar";
import { SidebarItem } from "../../blocks/shell/sidebar-item";
import {
  UserMenu,
  UserMenuMe,
  type UserMenuTheme,
} from "../../blocks/shell/user-menu";
import {
  userMenuLabels,
  userMenuMeLabels,
} from "../../blocks/shell/user-menu/user-menu.examples";
import { Icon } from "../../icon";
import { Breadcrumb } from "../../patterns/breadcrumb";
import { Badge } from "../../primitives/badge";
import { Button } from "../../primitives/button";
import {
  CommandPalette,
  type CommandPaletteItem,
} from "../../primitives/command-palette";
import { IconButton } from "../../primitives/icon-button";
import { Tile } from "../../primitives/tile";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { world } from "../story-data/world";
import { AgentSpend } from "../widgets/agent-spend";
import { storyAgentSpendInput } from "../widgets/agent-spend/agent-spend.fixtures";
import { AskedByYou } from "../widgets/asked-by-you";
import { storyAskedByYouInput } from "../widgets/asked-by-you/asked-by-you.fixtures";
import { AtWorkNow } from "../widgets/at-work-now";
import { storyAtWorkNowInput } from "../widgets/at-work-now/at-work-now.fixtures";
import { HomeGoals } from "../widgets/goals/home-content";
import { ThisWeek } from "../widgets/this-week";
import { storyThisWeekHome } from "../widgets/this-week/this-week.fixtures";

const areas = [
  { id: "home", label: "Home", icon: House },
  { id: "search", label: "Search", icon: SearchIcon },
  { id: "inbox", label: "Inbox", icon: Inbox },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers },
  { id: "agents", label: "Agents", icon: Bot },
] as const;

const sections = [
  { id: "overview", label: "Overview", icon: LayoutDashboard },
  { id: "goals", label: "Goals", icon: Target },
  { id: "tasks", label: "Tasks", icon: ListChecks },
  { id: "knowledge", label: "Knowledge", icon: BookOpen },
  { id: "files", label: "Files", icon: Folder },
  { id: "feed", label: "Feed", icon: Newspaper },
] as const;

const leadSections = [
  { id: "members", label: "Members", icon: Users },
  { id: "settings", label: "Settings", icon: SlidersHorizontal },
] as const;

type SpaceSection = (typeof sections | typeof leadSections)[number]["id"];
type Route =
  | { area: "spaces"; spaceId?: string; section?: SpaceSection; goal?: string }
  | { area: "home" | "inbox" | "feed" | "agents" | "me" };

const home: Route = { area: "home" };
const ops: Route = { area: "spaces", spaceId: "research", section: "overview" };

const spaceIcons = { wrench: Wrench, coins: Coins, tag: Tag };
const spaceTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const person = {
  name: world.me.name,
  email: world.me.email,
  initials: world.me.initial,
};
// Goals has no linked-row prop yet, so the story marks the row the link names.
function MarkLinkedGoal({
  goalKey,
  children,
}: {
  goalKey?: string;
  children: ReactNode;
}) {
  const root = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const rows = [
      ...(root.current?.querySelectorAll<HTMLElement>("li[data-goal-key]") ??
        []),
    ];
    for (const row of rows) {
      row.toggleAttribute("data-linked", row.dataset.goalKey === goalKey);
    }
  });
  return (
    <div ref={root} className={styles.linkedGoal}>
      {children}
    </div>
  );
}

const summaries = {
  agents: world.agents
    .filter(({ sponsor }) => sponsor === world.me.name)
    .map(({ name }) => name)
    .join(" and "),
  notifications: "Waiting on you · summary email 8:00 AM",
};

const recentGoalRoute = {
  area: "spaces",
  spaceId: recentWork.goal.space,
  section: "goals",
  goal: recentWork.goal.name,
} satisfies Route;

const recent: readonly CommandPaletteItem[] = [
  {
    id: "vendor",
    title: recentGoalRoute.goal,
    description: `Goal in ${recentWork.goalSpace.name} · updated 2h ago`,
    icon: Target,
  },
  {
    id: "research",
    title: recentWork.space.name,
    description: `Space · ${String(recentWork.space.people)} people, ${String(recentWork.space.agents)} ${recentWork.space.agents === 1 ? "agent" : "agents"}`,
    icon: Wrench,
  },
  {
    id: "refund",
    title: recentWork.requestTitle,
    description: `${recentWork.request.agent} asks you · ${recentWork.request.age} ago`,
    icon: Inbox,
  },
];

function Header({
  title,
  children,
  section,
  tile,
  edit,
}: {
  title: string;
  children: ReactNode;
  section?: boolean;
  tile?: ReactNode;
  edit?: boolean;
}) {
  return (
    <>
      {section && (
        <VisuallyHidden render={<h1 />} className={styles.phoneHeading}>
          {title}
        </VisuallyHidden>
      )}
      <div className={styles.hero} data-section={section || undefined}>
        <div className={styles.heroMain}>
          <h1>
            {tile}
            {title}
          </h1>
          <p>{children}</p>
        </div>
        {edit && <Button leadingIcon={LayoutGrid}>Edit layout</Button>}
      </div>
    </>
  );
}

function PagePlaceholder({ title, icon }: { title: string; icon: LucideIcon }) {
  return (
    <div className={styles.pagePlaceholder}>
      <Icon icon={icon} size="md" />
      <h1>{title}</h1>
      <p>
        This page isn’t drawn in this demo. Home, Spaces, and each space’s
        Overview and Goals are.
      </p>
    </div>
  );
}

function routeLabel(route: Route) {
  if (route.area === "spaces") {
    return (
      [...sections, ...leadSections].find(({ id }) => id === route.section)
        ?.label ?? "All spaces"
    );
  }
  if (route.area === "me") return world.me.first;
  if (route.area === "agents") return "My agents";
  return areas.find(({ id }) => id === route.area)?.label ?? "Home";
}

interface SpecimenProps {
  initial?: Route;
  initialBack?: Route;
  opening?: "search" | "switcher" | "account";
  phone?: boolean;
  worstCase?: boolean;
}

function ShellSpecimen({
  initial = home,
  initialBack,
  opening,
  phone,
  worstCase,
}: SpecimenProps) {
  const [route, setRoute] = useState(initial);
  const [lastSpace, setLastSpace] = useState(
    initial.area === "spaces" && initial.spaceId ? initial : ops,
  );
  const [back, setBack] = useState(initialBack);
  const paletteOrigin = useRef<HTMLElement | null>(null);
  const [palette, setPalette] = useState(opening === "search");
  const [theme, setTheme] = useState<UserMenuTheme>("system");
  const [changed, setChanged] = useState(true);
  const sampleSpaces = world.spaces.map(({ id, name }) => ({
    id,
    name,
    href: `/${world.org.slug}/${id}`,
  }));
  const sampleGoals = world.goals
    .filter((goal) => goal.state !== "achieved")
    .map((goal) => ({
      key: goal.key,
      name: goal.name,
      space: goal.space,
      state: goal.state,
      owner: goal.owner,
      passed: goal.passed,
      total: goal.total,
      checks: "checks" in goal ? goal.checks : undefined,
      reason: "reason" in goal ? goal.reason : undefined,
    }));
  const requests = ["r1", "r2", "r3"].flatMap((id) =>
    world.requests.filter((request) => request.id === id),
  );
  const deadlines = storyThisWeekHome.deadlines;
  const appearance = { value: theme, onValueChange: setTheme };

  function navigate(next: Route, from?: Route) {
    if (next.area === "spaces" && next.spaceId) {
      setLastSpace(next);
      if (next.spaceId === "ops") setChanged(false);
    }
    setRoute(next);
    setBack(from);
    setPalette(false);
  }

  function link(next: Route) {
    return (event: MouseEvent) => {
      event.preventDefault();
      navigate(next);
    };
  }

  const currentSpace =
    route.area === "spaces"
      ? world.spaces.find(({ id }) => id === route.spaceId)
      : undefined;
  const scopeId =
    currentSpace?.id ??
    (lastSpace.area === "spaces" ? lastSpace.spaceId : undefined);
  const scopes: AppShellScope[] = world.spaces.map((space) => ({
    id: space.id,
    label:
      worstCase && space.id === "research"
        ? "Operations, Procurement and Partnerships · Müller GmbH"
        : space.name,
    icon: spaceIcons[space.icon as keyof typeof spaceIcons],
    tone: spaceTones[space.tint],
    count: worstCase
      ? 184
      : requests.filter((request) => request.space === space.id).length,
    changed: changed && space.id === "ops",
  }));
  const selectedScope = scopes.find(({ id }) => id === scopeId) ?? scopes[0];
  if (!selectedScope)
    throw new Error("The shell specimen requires at least one space.");
  const currentScope = selectedScope;
  const count = worstCase ? 184 : requests.length;
  const navigation: AppShellItem[] = areas.map((area) => ({
    ...area,
    current: route.area === area.id,
    count: area.id === "inbox" ? count : undefined,
    changed: area.id === "spaces" && changed,
    description:
      area.id === "inbox" && count
        ? "Waiting on you"
        : area.id === "spaces" && changed
          ? "Spaces, a space changed"
          : undefined,
    onClick: (event) => {
      if (area.id === "search") {
        paletteOrigin.current = event.currentTarget;
        setPalette(true);
      } else {
        event.preventDefault();
        navigate(area.id === "spaces" ? lastSpace : { area: area.id });
      }
    },
    href: area.id === "search" ? undefined : `#${area.id}`,
  }));

  const phoneTabs = [
    ...navigation.filter(({ id }) =>
      ["home", "inbox", "feed", "spaces"].includes(id),
    ),
    {
      id: "me",
      label: "Me",
      icon: User,
      href: "#me",
      onClick: link({ area: "me" }),
      current: route.area === "me" || route.area === "agents",
    },
  ];
  const spaceRoute = (
    id: string,
    section: SpaceSection,
  ): Extract<Route, { area: "spaces" }> => ({
    area: "spaces",
    spaceId: id,
    section,
  });
  function scopeSwitcher(compact: boolean) {
    return (
      <AppShellScopeSwitcher
        scopes={scopes}
        current={currentScope}
        label={
          compact
            ? `${currentScope.label} in Rowanfield: switch space`
            : `${currentScope.label}: switch space`
        }
        parentLabel={world.org.name}
        groupLabel="Your spaces"
        allLabel="All spaces"
        createLabel="Create a space"
        onCreate={() => undefined}
        compact={compact}
        defaultOpen={opening === "switcher" || undefined}
        onSelect={(id) => {
          navigate(spaceRoute(id, "overview"));
        }}
        onAll={() => {
          navigate({ area: "spaces" });
        }}
      />
    );
  }
  const namespaceMenu = (compact: boolean) => (
    <NamespaceMenuStory
      name={world.org.name}
      initial={world.org.initial}
      presentation={compact ? "sheet" : "popover"}
    />
  );
  const sectionLinks = sections.map(({ id, label, icon }) => (
    <SidebarItem
      key={id}
      icon={icon}
      current={route.area === "spaces" && route.section === id}
      href={`#${currentScope.id}-${id}`}
      onClick={link(spaceRoute(currentScope.id, id))}
    >
      {label}
    </SidebarItem>
  ));

  const name = routeLabel(route);
  const currentSection = [...sections, ...leadSections].find(
    ({ id }) => route.area === "spaces" && id === route.section,
  );
  const currentArea = areas.find(({ id }) => id === route.area);
  const destinationSpaceId = currentSpace?.id ?? "research";
  const overview = Boolean(currentSpace) && currentSection?.id === "overview";

  function contents(compact: boolean) {
    const medium = compact ? "phone" : "M";
    const small = compact ? "phone" : "S";
    if (route.area === "me")
      return (
        <>
          <VisuallyHidden render={<h1 />}>Me</VisuallyHidden>
          <UserMenuMe
            labels={userMenuMeLabels}
            {...person}
            appearance={appearance}
            summaries={summaries}
            actions={{
              agents: {
                onSelect: () => {
                  navigate({ area: "agents" });
                },
              },
            }}
          />
        </>
      );
    if (route.area === "spaces" && !currentSpace)
      return (
        <>
          <Header title="All spaces">Your spaces in Rowanfield</Header>
          <div className={styles.spaces}>
            <button type="button" className={styles.spaceCard} data-create="">
              <span className={styles.createIcon}>
                <Icon icon={Plus} size="sm" />
              </span>
              <span className={styles.spaceName}>
                <b>Create a space</b>
                <small>Set a purpose and choose who can find it</small>
              </span>
            </button>
            {world.spaces.map((space, index) => {
              const scope = scopes[index];
              if (!scope) return null;
              return (
                <a
                  key={space.id}
                  className={styles.spaceCard}
                  href={`#${space.id}`}
                  onClick={link(spaceRoute(space.id, "overview"))}
                >
                  <Tile icon={scope.icon} tone={scope.tone} />
                  <span className={styles.spaceName}>
                    <b>
                      {scope.label}
                      {scope.changed && <Badge variant="dot" />}
                    </b>
                    <small>
                      {space.people} people · {space.agents}{" "}
                      {space.agents === 1 ? "agent" : "agents"}
                    </small>
                  </span>
                  <Badge count={scope.count} />
                </a>
              );
            })}
          </div>
        </>
      );
    if (
      route.area === "spaces" &&
      currentSpace &&
      currentSection?.id === "goals"
    ) {
      const spaceGoals = sampleGoals.filter(
        ({ space }) => space === currentSpace.id,
      );
      const goalCount = spaceGoals.length;
      return (
        <>
          <Header title="Goals" section>
            {goalCount} {goalCount === 1 ? "goal" : "goals"} in{" "}
            {currentSpace.name}
          </Header>
          <MarkLinkedGoal
            goalKey={sampleGoals.find(({ name }) => name === route.goal)?.key}
          >
            <HomeGoals
              variant="check-progress"
              detail
              phone={compact}
              limit={goalCount}
              day="2026-11-25"
              spaces={sampleSpaces}
              goals={spaceGoals}
            />
          </MarkLinkedGoal>
        </>
      );
    }
    if (route.area === "home" || overview) {
      const wait = (
        <AtWorkNow
          {...storyAtWorkNowInput}
          size={overview ? small : medium}
          headingLevel={2}
          scopeIds={currentSpace ? [currentSpace.id] : undefined}
          seeAll={{
            onClick: () => {
              navigate({ area: "agents" });
            },
          }}
        />
      );
      const asked = (
        <AskedByYou
          {...storyAskedByYouInput}
          records={[]}
          size={small}
          headingLevel={2}
        />
      );
      const goals = (
        <HomeGoals
          variant={currentSpace ? "check-progress" : undefined}
          detail={overview}
          phone={compact}
          day="2026-11-25"
          spaces={sampleSpaces}
          goals={
            currentSpace
              ? sampleGoals.filter(({ space }) => space === currentSpace.id)
              : sampleGoals
          }
          onOpen={() => {
            navigate(spaceRoute(destinationSpaceId, "goals"), route);
          }}
        />
      );
      return (
        <>
          {currentSpace ? (
            <Header
              title={currentScope.label}
              section
              edit
              tile={<Tile icon={currentScope.icon} tone={currentScope.tone} />}
            >
              {currentSpace.people} people · {currentSpace.agents} agents
            </Header>
          ) : (
            <Header title="Hello, Elena" edit>
              <b>
                {count
                  ? `${String(count)} wait${count === 1 ? "s" : ""} on you.`
                  : "Nothing waits on you."}
              </b>{" "}
              One goal is off track.
            </Header>
          )}
          <div className={styles.grid}>
            <div className={styles.span}>{overview ? goals : wait}</div>
            <div>{asked}</div>
            <div className={styles.span}>
              <AgentSpend
                {...storyAgentSpendInput}
                size={medium}
                headingLevel={2}
              />
            </div>
            <div>{overview ? wait : goals}</div>
            <div className={styles.full}>
              <ThisWeek
                today={storyThisWeekHome.today}
                viewerId={storyThisWeekHome.viewerId}
                deadlines={deadlines}
                scopeIds={currentSpace ? [currentSpace.id] : undefined}
                size={compact ? "phone" : "L"}
                headingLevel={2}
              />
            </div>
          </div>
        </>
      );
    }
    return (
      <PagePlaceholder
        title={name}
        icon={currentSection?.icon ?? currentArea?.icon ?? User}
      />
    );
  }

  return (
    <div className={styles.specimen} data-width={phone ? "phone" : undefined}>
      <AppShell
        className={styles.stage}
        areas={navigation}
        phoneTabs={phoneTabs}
        namespaceMenu={namespaceMenu(false)}
        account={
          <UserMenu
            labels={userMenuLabels}
            {...person}
            label="E, Elena: your account"
            placement="rail"
            railLabel="Elena"
            defaultOpen={opening === "account" || undefined}
            appearance={appearance}
            actions={{
              profile: {
                onSelect: () => {
                  navigate({ area: "me" });
                },
              },
            }}
          />
        }
        sidebar={
          route.area === "spaces" ? (
            <Sidebar
              layout="shell"
              header={scopeSwitcher(false)}
              aria-label={`${currentScope.label} sections`}
            >
              {sectionLinks}
              {currentScope.id === "research" && (
                <li className={styles.divider} aria-hidden="true" />
              )}
              {currentScope.id === "research" &&
                leadSections.map(({ id, icon, label }) => (
                  <SidebarItem
                    key={id}
                    icon={icon}
                    current={route.section === id}
                    href={`#research-${id}`}
                    onClick={link(spaceRoute("research", id))}
                  >
                    {label}
                  </SidebarItem>
                ))}
            </Sidebar>
          ) : undefined
        }
        breadcrumb={
          <Breadcrumb
            label="You are here"
            current={name}
            ancestors={[]}
            prefix={currentSpace ? currentScope.label : undefined}
          />
        }
        phoneIdentity={({ compact }) =>
          compact && (currentSpace ? scopeSwitcher(true) : namespaceMenu(true))
        }
        phoneSections={
          currentSpace && (
            <AppShellSections
              label={`${currentScope.label} sections`}
              sections={sections.map(({ id, label }) => ({
                id,
                label,
                href: `#${currentScope.id}-${id}`,
                current: currentSection?.id === id,
                onClick: link(spaceRoute(currentScope.id, id)),
              }))}
            />
          )
        }
        back={
          back && (
            <Button
              leadingIcon={ArrowLeft}
              onClick={() => {
                navigate(back);
              }}
            >
              {routeLabel(back)}
            </Button>
          )
        }
        search={({ compact }) => (
          <CommandPalette
            open={palette}
            onOpenChange={(open) => {
              setPalette(open);
              if (!open && paletteOrigin.current) {
                const origin = paletteOrigin.current;
                paletteOrigin.current = null;
                requestAnimationFrame(() => {
                  origin.focus({ preventScroll: true });
                });
              }
            }}
            mode="named"
            presentation={compact ? "phone" : "desktop"}
            trigger={
              compact ? (
                <IconButton
                  className={styles.search}
                  label="Search"
                  icon={SearchIcon}
                />
              ) : undefined
            }
            placeholder="Search goals, tasks, people and spaces"
            emptyMessage="No matches"
            recent={recent}
            groups={[{ id: "matches", label: "Results", items: recent }]}
            onSelect={({ id }) => {
              if (id === "vendor") navigate(recentGoalRoute, route);
              else navigate(id === "research" ? ops : { area: "inbox" });
            }}
          />
        )}
      >
        {({ compact }) => contents(compact)}
      </AppShell>
    </div>
  );
}

const meta = {
  title: "Product/Compositions/AppShell",
  component: ShellSpecimen,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof ShellSpecimen>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Home: Story = {};
export const Phone: Story = { args: { phone: true } };
export const Overview: Story = { args: { initial: ops } };
export const SwitchSpace: Story = {
  args: { initial: ops, opening: "switcher" },
};
export const AllSpaces: Story = { args: { initial: { area: "spaces" } } };
export const LinkedGoal: Story = {
  args: {
    initial: {
      area: "spaces",
      spaceId: "ops",
      section: "goals",
      goal: "Vendor payments",
    },
    initialBack: home,
  },
};
export const Search: Story = { args: { opening: "search" } };
export const InboxRoute: Story = { args: { initial: { area: "inbox" } } };
export const Feed: Story = { args: { initial: { area: "feed" } } };
export const Me: Story = { args: { initial: { area: "me" } } };
export const NamespaceMenu: Story = {
  play: async ({ canvasElement, userEvent }) => {
    const trigger = canvasElement.querySelector<HTMLElement>(
      "[data-namespace-menu-trigger]",
    );
    if (!trigger) throw new Error("Expected namespace menu trigger");
    await userEvent.click(trigger);
  },
};
export const Account: Story = { args: { opening: "account" } };
export const LongNames: Story = { args: { initial: ops, worstCase: true } };
