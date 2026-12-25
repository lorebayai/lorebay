import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  BookOpen,
  Building2,
  Check,
  ChevronRight,
  Coins,
  Flag,
  Plus,
  Tag,
  Wrench,
} from "lucide-react";
import {
  useId,
  useState,
  type KeyboardEvent,
  type MouseEventHandler,
  type ReactNode,
} from "react";
import { Icon } from "../../../icon";
import { EmptyState } from "../../../patterns/empty-state";
import { Button } from "../../../primitives/button";
import {
  createToaster,
  Toast,
  ToastRegion,
  ToastTitle,
} from "../../../primitives/toast";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import {
  SpaceCard,
  type SpaceAccess,
  type SpaceAgent,
  type SpaceCardProps,
} from "./space-card";
import styles from "./space-card.stories.module.css";

const countFormat = new Intl.NumberFormat("en-US");
const countLabel = (count: number, singular: string, plural = `${singular}s`) =>
  `${countFormat.format(count)} ${count === 1 ? singular : plural}`;

type StorySpace = SpaceCardProps & { id: string };
type State = "Demo" | "Agent asked" | "No spaces" | "Worst case";
type Filter = "All" | "Open" | "Private" | "Archived";

const states: readonly State[] = [
  "Demo",
  "Agent asked",
  "No spaces",
  "Worst case",
];
const filters: readonly Filter[] = ["All", "Open", "Private", "Archived"];
const { org } = world;
const icons = { wrench: Wrench, coins: Coins, tag: Tag, flag: Flag };
const tones = ["tint-1", "tint-2", "tint-3"] as const;
const path = (id: string) => `/${org.slug}/${id}`;

function face(name: string) {
  return { id: name, name };
}

function agent(name: string): SpaceAgent {
  const entry = world.agents.find((item) => item.name === name);
  return { id: name, name, tone: tones[(entry?.tint ?? 1) - 1] };
}

const membersBySpace: Record<string, { people: string[]; agents: string[] }> = {
  research: {
    people: ["Elena Ortiz", "Miles Carter", "Alex Novak"],
    agents: ["Harbor", "Tide"],
  },
  ops: {
    people: ["Dana Brooks", "Elena Ortiz", "Alex Novak"],
    agents: ["Scout"],
  },
  crew: {
    people: ["Priya Nair", "Elena Ortiz", "Dana Brooks"],
    agents: ["Quill"],
  },
};

const yours: StorySpace[] = world.spaces.map((space) => {
  const members = membersBySpace[space.id];
  return {
    id: space.id,
    name: space.name,
    icon: icons[space.icon as keyof typeof icons],
    tone: tones[space.tint - 1],
    lead: space.lead,
    changed: space.id === "ops",
    waiting: space.id === "research" ? 2 : undefined,
    access: {
      kind: "member",
      href: path(space.id),
      role: space.lead ? "Owner" : "Contributor",
      goals: world.goals
        .filter((goal) => goal.state !== "achieved")
        .filter((goal) => goal.space === space.id)
        .map((goal) => ({ ...goal, id: goal.key })),
      people: space.people,
      agents: space.agents,
      faces: members?.people.map(face),
      marks: members?.agents.map(agent),
    },
  };
});

const handbook: StorySpace = {
  id: "handbook",
  name: "Company handbook",
  icon: BookOpen,
  tone: "tint-2",
  access: {
    kind: "open",
    href: path("handbook"),
    description: "How we work at Rowanfield",
    people: 16,
    agents: 2,
  },
};
const leadership: StorySpace = {
  id: "leadership",
  name: "Leadership",
  icon: Building2,
  tone: "tint-3",
  access: { kind: "private", href: path("leadership"), orgName: org.name },
};
const archived: StorySpace[] = world.archivedSpaces.map((space) => ({
  id: space.id,
  name: space.name,
  icon: icons[space.icon as keyof typeof icons],
  tone: tones[space.tint - 1],
  access: { kind: "archived", href: path(space.id), archived: space.archived },
}));
const asked: StorySpace = {
  ...handbook,
  access: {
    kind: "member",
    href: path(handbook.id),
    role: "Contributor",
    goals: [],
    knowledge: "Knowledge · 24 entries",
    people: 16,
    agents: 2,
    faces: ["Alex Novak", "Elena Ortiz", "Miles Carter"].map(face),
    marks: [agent("Tide")],
    request: { agent: agent("Tide"), age: "2 h", waitingOn: "Alex Novak" },
  },
};

const longOrg = "Northwind Industries Holdings International";
const longEntry =
  "Refunds for partner orders shipped outside the EU before the holiday cutoff";
const reconciler = agent("Accounts-Payable-Reconciler-West");
const shortName = face("Al");
const cjkName = face("王小明");
const worstYours: StorySpace[] = [
  {
    id: "northwind",
    name: longOrg,
    icon: Building2,
    tone: "tint-2",
    lead: true,
    changed: true,
    waiting: 312,
    access: {
      kind: "member",
      href: path("northwind"),
      role: "Owner",
      people: 1284,
      agents: 41,
      goals: Array.from({ length: 40 }, (_, index) => ({
        id: `G-${String(index + 1)}`,
        name: index ? `G-${String(index + 1)}` : longEntry,
        state: index < 3 ? "off" : index < 9 ? "risk" : "on",
      })),
      faces: [face("Aleksandra Wiśniewska-Kowalczyk"), cjkName, shortName],
      marks: [reconciler, agent("Harbor")],
    },
  },
  {
    id: "qa",
    name: "QA",
    icon: Check,
    tone: "tint-1",
    waiting: 1,
    access: {
      kind: "member",
      href: path("qa"),
      role: "Owner",
      people: 1,
      agents: 1,
      goals: [{ id: "release", name: "Release checks", state: "risk" }],
      faces: [shortName],
      marks: [reconciler],
    },
  },
  {
    id: "refunds",
    name: longEntry,
    icon: Coins,
    tone: "tint-3",
    access: {
      kind: "member",
      href: path("refunds"),
      role: "Contributor",
      people: 2,
      agents: 0,
      goals: [],
      knowledge: "Knowledge · 1 entry",
      faces: [face("Elena Ortiz"), cjkName],
    },
  },
];
const worstMore: StorySpace[] = [
  {
    ...handbook,
    name: `${longOrg} handbook`,
    access: {
      kind: "open",
      href: path(handbook.id),
      description: `How we work at ${longOrg}, from expense rules to the holiday cutoff`,
      people: 1284,
      agents: 1,
    },
  },
  { ...leadership, name: `Leadership offsite for ${longOrg}` },
];

function EmptyIllustration() {
  return (
    <svg
      className={styles.illustration}
      width="96"
      height="72"
      viewBox="0 0 96 72"
      aria-hidden="true"
    >
      <ellipse
        fill="var(--illustration-water-light)"
        cx="48"
        cy="62"
        rx="42"
        ry="7"
      />
      <rect
        fill="var(--illustration-object-shade)"
        x="12"
        y="30"
        width="26"
        height="26"
        rx="8"
      />
      <rect
        fill="var(--illustration-water)"
        x="58"
        y="30"
        width="26"
        height="26"
        rx="8"
      />
      <rect
        fill="var(--illustration-object)"
        x="32"
        y="16"
        width="32"
        height="40"
        rx="9"
      />
      <circle fill="var(--illustration-prop)" cx="64" cy="16" r="6" />
    </svg>
  );
}

function useInteractions() {
  const [toaster] = useState(() => createToaster());
  const notify = (text: string) => toaster(`Opens ${text}.`);
  function withActions({ access, name, ...space }: StorySpace): StorySpace {
    const onOpen: MouseEventHandler<HTMLAnchorElement> = (event) => {
      event.preventDefault();
      notify(access.kind === "archived" ? `${name}, read-only` : name);
    };
    const boundAccess: SpaceAccess =
      access.kind === "open" || access.kind === "private"
        ? {
            ...access,
            onOpen,
            onJoin: () => {
              if (
                access.kind === "private" ||
                window.matchMedia("(prefers-reduced-motion: reduce)").matches
              )
                return;
              return new Promise<void>((resolve) =>
                window.setTimeout(resolve, 600),
              );
            },
          }
        : { ...access, onOpen };
    return { ...space, name, access: boundAccess };
  }
  return {
    withActions,
    notify,
    toasts: (
      <ToastRegion toaster={toaster}>
        {() => (
          <Toast>
            <ToastTitle />
          </Toast>
        )}
      </ToastRegion>
    ),
  };
}

function CardList({
  spaces,
  phone = false,
}: {
  spaces: readonly StorySpace[];
  phone?: boolean;
}) {
  return (
    <div className={phone ? styles.phoneList : styles.grid}>
      {spaces.map(({ id, ...space }) => (
        <SpaceCard key={id} {...space} variant={phone ? "phone" : "card"} />
      ))}
    </div>
  );
}

function MoreSpaces({
  spaces,
  archives,
}: {
  spaces: readonly StorySpace[];
  archives: readonly StorySpace[];
}) {
  const id = useId();
  const [filter, setFilter] = useState<Filter>("All");
  const visible =
    filter === "Archived"
      ? archives
      : spaces.filter(
          ({ access }) =>
            filter === "All" || access.kind === filter.toLowerCase(),
        );

  function handleKey(event: KeyboardEvent<HTMLButtonElement>) {
    const current = filters.indexOf(filter);
    const destinations: Partial<Record<string, number>> = {
      Home: 0,
      End: filters.length - 1,
      ArrowLeft: (current + filters.length - 1) % filters.length,
      ArrowRight: (current + 1) % filters.length,
    };
    const next = destinations[event.key];
    const nextFilter = next === undefined ? undefined : filters[next];
    if (next === undefined || nextFilter === undefined) return;
    event.preventDefault();
    const buttons =
      event.currentTarget.parentElement?.querySelectorAll("button");
    buttons?.[next]?.focus();
    setFilter(nextFilter);
  }

  return (
    <section className={styles.section}>
      <div className={styles.filterRow}>
        <h2 className={styles.sectionTitle}>
          {filter === "Archived" ? "Archived" : `More in ${org.name}`} ·{" "}
          {visible.length}
        </h2>
        <div
          className={styles.tabs}
          role="tablist"
          aria-label="Narrow the list"
        >
          {filters.map((item) => (
            <button
              key={item}
              type="button"
              role="tab"
              id={`${id}-${item.toLowerCase()}`}
              aria-selected={filter === item}
              aria-controls={`${id}-panel`}
              tabIndex={filter === item ? 0 : -1}
              onClick={() => {
                setFilter(item);
              }}
              onKeyDown={handleKey}
            >
              {item}
            </button>
          ))}
        </div>
      </div>
      <div
        id={`${id}-panel`}
        role="tabpanel"
        aria-labelledby={`${id}-${filter.toLowerCase()}`}
      >
        {visible.length ? (
          <CardList spaces={visible} />
        ) : (
          <p className={styles.noResults}>
            No {filter.toLowerCase()} spaces you could join.
          </p>
        )}
      </div>
    </section>
  );
}

function PageTitle({ count, action }: { count: number; action?: ReactNode }) {
  return (
    <div className={styles.heading}>
      <div>
        <h1>Spaces</h1>
        <p>
          {org.name}
          {count > 0 && ` · ${countLabel(count, "space")}`}
        </p>
      </div>
      {action}
    </div>
  );
}

function GridStory({ initial }: { initial: State }) {
  const [state, setState] = useState(initial);
  const { withActions, notify, toasts } = useInteractions();
  const mine =
    state === "Worst case"
      ? worstYours
      : state === "Agent asked"
        ? [...yours, asked]
        : yours;
  const more =
    state === "Worst case"
      ? worstMore
      : state === "Agent asked"
        ? [leadership]
        : [handbook, leadership];
  const empty = state === "No spaces";
  const create = (
    <Button
      leadingIcon={Plus}
      variant={empty ? "primary" : "secondary"}
      onClick={() => notify("Create a space")}
    >
      Create a space
    </Button>
  );

  return (
    <div className={styles.stage}>
      <div className={styles.states} role="group" aria-label="State">
        {states.map((item) => (
          <button
            key={item}
            type="button"
            aria-pressed={item === state}
            onClick={() => {
              setState(item);
            }}
          >
            {item}
          </button>
        ))}
      </div>
      <div className={styles.pane}>
        <div className={styles.breadcrumb}>
          {org.name}
          <Icon icon={ChevronRight} />
          <b>Spaces</b>
        </div>
        <div className={styles.body}>
          <PageTitle
            count={empty ? 0 : mine.length + more.length}
            action={empty ? null : create}
          />
          {empty ? (
            <EmptyState
              className={styles.empty}
              sample={<EmptyIllustration />}
              title="No spaces yet"
              description="A space holds a team's goals, tasks and Knowledge. You can create the first one."
              action={create}
            />
          ) : (
            <>
              <section className={styles.section}>
                <h2 className={styles.sectionTitle}>
                  Your spaces · {mine.length}
                </h2>
                <CardList spaces={mine.map(withActions)} />
              </section>
              <MoreSpaces
                key={state}
                spaces={more.map(withActions)}
                archives={archived.map(withActions)}
              />
            </>
          )}
        </div>
      </div>
      {toasts}
    </div>
  );
}

function PhoneStory() {
  const { withActions, toasts } = useInteractions();
  return (
    <div className={styles.phone}>
      <PhoneStoryShell tab="Spaces">
        <div className={styles.phoneBody}>
          <PageTitle count={5} />
          <CardList spaces={yours.map(withActions)} phone />
          <h2 className={styles.sectionTitle}>More in {org.name} · 2</h2>
          <CardList spaces={[handbook, leadership].map(withActions)} phone />
        </div>
      </PhoneStoryShell>
      {toasts}
    </div>
  );
}

const meta = {
  title: "Product/Spaces/SpaceCard",
  component: SpaceCard,
  args: handbook,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SpaceCard>;

export default meta;
type Story = StoryObj<typeof meta>;

export const CardGrid: Story = {
  render: () => <GridStory initial="Demo" />,
};
export const OnAPhone: Story = {
  render: () => <PhoneStory />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const AgentAsked: Story = {
  args: asked,
  render: () => <GridStory initial="Agent asked" />,
};
export const NoSpaces: Story = {
  render: () => <GridStory initial="No spaces" />,
};
export const WorstCase: Story = {
  render: () => <GridStory initial="Worst case" />,
};
export const JoinUnavailable: Story = {
  args: handbook,
  parameters: { layout: "padded" },
};
