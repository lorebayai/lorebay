import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  BookOpen,
  Coins,
  Folder,
  House,
  Inbox,
  Layers,
  ListChecks,
  Newspaper,
  Search,
  Tag,
  Target,
  User,
  Users,
  Wrench,
  type LucideIcon,
} from "lucide-react";
import { useRef, type ComponentProps, type ReactNode } from "react";
import {
  AppShell,
  AppShellScopeSwitcher,
  type AppShellScope,
} from "../../blocks/shell/app-shell";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Badge } from "../../primitives/badge";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Link } from "../../primitives/link";
import {
  Tabs,
  TabsIndicator,
  TabsList,
  TabsPanel,
  TabsTab,
} from "../../primitives/tabs";
import appShellStage from "../../blocks/shell/app-shell/app-shell-stories.module.css";
import styles from "../../primitives/tabs/tabs.stories.module.css";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { FileTile } from "../files/file-tile";
import { folderFiles } from "../files/file-tile/file-tile.fixtures";
import { CheckPips } from "../goals/check-pips";
import { EntryRow, EntryRowList } from "../knowledge/entry-row";
import { RequestRow, type RequestRowData } from "../requests/request-row";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel, type StatusState } from "../shared/status-label";
import { agent, member, space, world } from "../story-data/world";
import { TaskStrip } from "../tasks/task-strip";
import phoneStyles from "./interactive-phone-stories.module.css";

const meta = { title: "Product/Compositions/Tabs" } satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;
const phoneViewport = { viewport: { value: "phone", isRotated: false } };
const number = new Intl.NumberFormat("en-US");
const longName = "Maximiliana Oyelaran-Featherstonehaugh";
const longCompany = "Rowanfield Holdings International Research & Development";
const spaceIcons: Partial<Record<string, LucideIcon>> = {
  coins: Coins,
  tag: Tag,
  wrench: Wrench,
};
const tintTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

type TrayExampleProps = {
  icon: LucideIcon;
  title: string;
  layout?: "members";
  children: ReactNode;
};

function TrayExample({ icon, title, layout, children }: TrayExampleProps) {
  return (
    <Tray>
      <TrayHeader icon={icon} heading={<h2>{title}</h2>} />
      <Card className={styles.sheet} data-layout={layout}>
        {children}
      </Card>
    </Tray>
  );
}

type Request = {
  id: string;
  q: string;
  kind: RequestRowData["kind"];
  space: string;
  age: string;
  agent?: string;
  who?: string;
  fig?: string;
  blocking?: boolean;
};

function RequestRows({
  requests,
  phone,
}: {
  requests: readonly Request[];
  phone?: boolean;
}) {
  return (
    <ul role="list" className={styles.rows}>
      {requests.map((request) => {
        const asker = request.agent ? agent(request.agent) : undefined;
        const requestSpace = space(request.space);
        const spaceIcon = requestSpace && spaceIcons[requestSpace.icon];
        return (
          <li key={request.id}>
            <RequestRow
              variant={phone ? "phone" : "inbox"}
              request={{
                question: request.q,
                kind: request.kind,
                space: requestSpace?.name ?? request.space,
                age: request.age,
                figure: request.fig,
                blocking: request.blocking,
              }}
              provenance={
                asker ? (
                  <AgentMark
                    name={asker.name}
                    harness={asker.harness}
                    tone={tintTones[asker.tint]}
                  />
                ) : (
                  requestSpace &&
                  spaceIcon && (
                    <Tile
                      icon={spaceIcon}
                      tone={tintTones[requestSpace.tint]}
                      size="sm"
                    />
                  )
                )
              }
              actions={
                request.who && (
                  <StatusLabel
                    object="request"
                    state="waiting"
                    who={request.who}
                  />
                )
              }
            />
          </li>
        );
      })}
    </ul>
  );
}

const inboxSections = [
  { value: "mine", name: "Waiting on you", empty: "Nothing waits on you" },
  {
    value: "others",
    name: "Waiting on people",
    empty: "Nothing waits on others",
  },
  { value: "asked", name: "Asked by you", empty: "Nothing you asked is open" },
] as const;

const normalRequests = {
  mine: world.requests.slice(0, 3),
  others: world.waitingOnOthers,
  asked: world.askedByElena,
};
const longRequests = {
  mine: normalRequests.mine.map((request, index) => ({
    ...request,
    q:
      [
        `Pay ${longCompany} for the October consulting retainer and travel?`,
        "Refund order #4821 in full? The customer wrote three times about q4-vendor-payments-reconciliation-final-final-v7-signed.pdf.",
        "割引ルールを一つにまとめる",
      ][index] ?? request.q,
    fig: index === 0 ? "$1,284,000.00" : request.fig,
  })),
  others: normalRequests.others.map((request, index) =>
    index === 0 ? { ...request, who: longName } : request,
  ),
  asked: normalRequests.asked.map((request, index) =>
    index === 0
      ? {
          ...request,
          who: longName,
          q: `Approve the Q4 forecast for ${longCompany}?`,
        }
      : request,
  ),
};

function ProductInbox({
  state = "filled",
}: {
  state?: "filled" | "empty" | "large";
}) {
  const requests = state === "large" ? longRequests : normalRequests;
  const counts =
    state === "large"
      ? [1284, 1284, 37]
      : [3, requests.others.length, requests.asked.length];
  return (
    <main className={styles.stage}>
      <TrayExample icon={Inbox} title="Inbox">
        <Tabs className={styles.inboxTabs} defaultValue="mine">
          <TabsList aria-label="Inbox">
            {inboxSections.map(({ value, name }, index) => {
              const count = state === "empty" ? 0 : counts[index];
              return (
                <TabsTab key={value} value={value}>
                  {name}
                  {!!count && (
                    <>
                      <VisuallyHidden>, {number.format(count)}</VisuallyHidden>
                      <Badge
                        aria-hidden="true"
                        size="sm"
                        variant={value === "mine" ? "count" : "total"}
                        count={value === "mine" ? count : undefined}
                      >
                        {value === "mine" ? undefined : number.format(count)}
                      </Badge>
                    </>
                  )}
                </TabsTab>
              );
            })}
            <TabsIndicator />
          </TabsList>
          {inboxSections.map(({ value, empty }) => (
            <TabsPanel key={value} value={value} keepMounted>
              {state === "empty" ? (
                <p className={styles.empty}>{empty}</p>
              ) : (
                <RequestRows requests={requests[value]} />
              )}
            </TabsPanel>
          ))}
        </Tabs>
      </TrayExample>
    </main>
  );
}

type Member = { name: string; role: "Admin" | "Member"; initial: string };

function MemberList({ members }: { members: readonly Member[] }) {
  return (
    <ul role="list" className={styles.rows}>
      {members.map(({ name, role, initial }) => (
        <li className={styles.row} key={name}>
          <Avatar aria-hidden="true" size="sm">
            <AvatarFallback>{initial}</AvatarFallback>
          </Avatar>
          <span className={styles.memberCopy}>
            {name}
            <small className={styles.meta}>{role}</small>
          </span>
        </li>
      ))}
    </ul>
  );
}

function ProductMembers({
  worst = false,
  initial = "all",
}: {
  worst?: boolean;
  initial?: "all" | "admins";
}) {
  const members = world.members.map(({ id }, index): Member => {
    const person = member(id);
    if (!person)
      throw new Error("The Members list requires a name for each membership.");
    if (worst && index === 0)
      return { name: longName, role: person.role, initial: "M" };
    if (worst && index === 2)
      return { name: "李 (you)", role: person.role, initial: "李" };
    return {
      name:
        person.name === world.me.name ? `${person.name} (you)` : person.name,
      role: person.role,
      initial: person.initial,
    };
  });
  const admins = members.filter(({ role }) => role === "Admin");
  const allCount = worst ? 1284 : members.length;
  const adminCount = worst ? 99 : admins.length;

  return (
    <main className={styles.stage}>
      <TrayExample icon={Users} title="Members" layout="members">
        <Tabs defaultValue={initial} variant="segmented">
          <TabsList aria-label="Members">
            <TabsTab value="all" aria-label={`All, ${number.format(allCount)}`}>
              All{" "}
              <Badge aria-hidden="true" variant="total">
                {number.format(allCount)}
              </Badge>
            </TabsTab>
            <TabsTab
              value="admins"
              aria-label={`Admins, ${number.format(adminCount)}`}
            >
              Admins{" "}
              <Badge aria-hidden="true" variant="total" count={adminCount} />
            </TabsTab>
            <TabsIndicator />
          </TabsList>
          <TabsPanel value="all" keepMounted>
            <MemberList members={members} />
            {worst && (
              <p className={styles.more}>
                <Link render={<button type="button" />}>
                  {number.format(allCount - members.length)} more
                </Link>
              </p>
            )}
          </TabsPanel>
          <TabsPanel value="admins" keepMounted>
            <MemberList members={admins} />
          </TabsPanel>
        </Tabs>
      </TrayExample>
    </main>
  );
}

const sectionNames = [
  {
    name: "Overview",
    title: "Waiting on you in Customer research",
    icon: Inbox,
  },
  { name: "Goals", title: "Goals", icon: Target },
  { name: "Tasks", title: "Tasks", icon: ListChecks },
  { name: "Knowledge", title: "Knowledge", icon: BookOpen },
  { name: "Files", title: "Files", icon: Folder },
  { name: "Feed", title: "Feed", icon: Newspaper },
] as const;

const taskStates = {
  Working: "working",
  Failed: "failed",
  Quiet: "quiet",
  Waiting: "waiting",
  Done: "done",
  "To review": "done",
  Delivered: "done",
  Planned: "planned",
} satisfies Record<(typeof world.tasks)[number]["state"], StatusState<"task">>;

const knowledgeStates = {
  "To review": "to-review",
  Current: "current",
  Stale: "stale",
  Draft: "draft",
} satisfies Record<
  (typeof world.knowledge)[number]["state"],
  StatusState<"knowledge">
>;

function OpsGoals({ worst }: { worst?: boolean }) {
  return (
    <ul role="list" className={styles.rows}>
      {world.goals
        .filter(({ space }) => space === "research")
        .map((goal, index) => {
          const name =
            worst && index === 0
              ? "Crew launch for every reseller in the Americas, EMEA and APAC"
              : goal.name;
          return (
            <li className={styles.goal} key={goal.key}>
              <div>
                <h3 className={styles.goalTitle}>{name}</h3>
                <p className={styles.meta}>due {goal.due}</p>
              </div>
              <StatusLabel object="goal" state={goal.state} />
              <CheckPips
                className={styles.checks}
                name={name}
                checks={goal.checks}
                agent={goal.agent}
              />
            </li>
          );
        })}
    </ul>
  );
}

function SectionContent({
  section,
  worst,
}: {
  section: (typeof sectionNames)[number]["name"];
  worst?: boolean;
}) {
  switch (section) {
    case "Overview":
      return (
        <RequestRows
          requests={world.requests
            .filter(({ space }) => space === "research")
            .slice(0, 3)}
          phone
        />
      );
    case "Goals":
      return <OpsGoals worst={worst} />;
    case "Tasks":
      return (
        <ul role="list" className={styles.rows}>
          {world.tasks
            .filter(({ space }) => space === "research")
            .map((task) => (
              <TaskStrip
                key={task.key}
                task={{
                  taskKey: task.key,
                  title: task.title,
                  state: taskStates[task.state],
                  age: task.age,
                  since: task.state === "Quiet" ? task.age : undefined,
                  who: task.state === "Waiting" ? "Miles Carter" : undefined,
                }}
              />
            ))}
        </ul>
      );
    case "Knowledge":
      return (
        <EntryRowList>
          {world.knowledge
            .filter(({ space }) => space === "research")
            .map((entry) => (
              <EntryRow
                key={entry.title}
                variant="compact"
                name={entry.title}
                href="#knowledge"
                render={({ children, ...props }: ComponentProps<"a">) => (
                  <a {...props}>
                    {children}
                    <StatusLabel
                      className={styles.knowledgeStatus}
                      object="knowledge"
                      state={knowledgeStates[entry.state]}
                    />
                  </a>
                )}
              />
            ))}
        </EntryRowList>
      );
    case "Files":
      return (
        <ul role="list" className={styles.rows}>
          {folderFiles
            .filter(({ name }) =>
              world.files.some(
                (file) =>
                  file.name === name &&
                  ["Harbor", "Miles Carter"].includes(file.by),
              ),
            )
            .map((file) => (
              <li key={file.name}>
                <FileTile {...file} href="#files" variant="row" />
              </li>
            ))}
        </ul>
      );
    case "Feed":
      return (
        <p className={styles.empty}>Nothing new in Ops since you looked.</p>
      );
  }
}

const phoneTabs = [
  { id: "home", label: "Home", icon: House },
  { id: "inbox", label: "Inbox", icon: Inbox, count: 3 },
  { id: "feed", label: "Feed", icon: Newspaper },
  { id: "spaces", label: "Spaces", icon: Layers, current: true },
  { id: "me", label: "Me", icon: User },
];

const scopes: AppShellScope[] = world.spaces.map(
  ({ id, name, icon, tint }) => ({
    id,
    label: name,
    icon: spaceIcons[icon] ?? Layers,
    tone: tintTones[tint],
  }),
);

function OpsPhone({ worst }: { worst?: boolean }) {
  const frame = useRef<HTMLDivElement>(null);
  const ops = scopes.find(({ id }) => id === "research");
  if (!ops) throw new Error("The space tabs require a sample space.");

  return (
    <div ref={frame} className={phoneStyles.frame} data-context="tabs">
      <Tabs
        defaultValue="Goals"
        variant="section"
        onValueChange={() => {
          frame.current?.querySelector("main")?.scrollTo({ top: 0 });
        }}
      >
        <AppShell
          className={appShellStage.stage}
          areas={[]}
          phoneTabs={phoneTabs}
          breadcrumb={null}
          phoneIdentity={() => (
            <div inert>
              <AppShellScopeSwitcher
                compact
                scopes={scopes}
                current={ops}
                label="Switch space"
                parentLabel={world.org.name}
                groupLabel="Your spaces"
                allLabel="All spaces"
                createLabel="Create a space"
                onCreate={() => undefined}
                onSelect={() => undefined}
                onAll={() => undefined}
              />
            </div>
          )}
          search={() => (
            <div inert>
              <IconButton icon={Search} label="Search" />
            </div>
          )}
          phoneSections={
            <nav aria-label="Space sections">
              <TabsList aria-label="Ops sections">
                {sectionNames.map(({ name }) => (
                  <TabsTab key={name} value={name}>
                    {name}
                  </TabsTab>
                ))}
                <TabsIndicator />
              </TabsList>
            </nav>
          }
        >
          <VisuallyHidden render={<h1 />}>{ops.label}</VisuallyHidden>
          {sectionNames.map(({ name, title, icon }) => (
            <TabsPanel key={name} value={name} keepMounted>
              <TrayExample title={title} icon={icon}>
                <SectionContent section={name} worst={worst} />
              </TrayExample>
            </TabsPanel>
          ))}
        </AppShell>
      </Tabs>
    </div>
  );
}

export const InboxFilled: Story = { render: () => <ProductInbox /> };
export const InboxEmpty: Story = {
  render: () => <ProductInbox state="empty" />,
};
export const InboxWorstCase: Story = {
  render: () => <ProductInbox state="large" />,
};
export const Members: Story = { render: () => <ProductMembers /> };
export const MembersWorstCase: Story = {
  render: () => <ProductMembers worst initial="admins" />,
};
export const OpsSectionsOnPhone: Story = {
  globals: phoneViewport,
  parameters: { layout: "fullscreen" },
  render: () => <OpsPhone />,
};
export const OpsSectionsWorstCase: Story = {
  ...OpsSectionsOnPhone,
  render: () => <OpsPhone worst />,
};
