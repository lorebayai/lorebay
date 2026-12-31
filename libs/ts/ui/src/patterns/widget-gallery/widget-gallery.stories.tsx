"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  Activity,
  BookOpen,
  Bot,
  CalendarDays,
  CheckCheck,
  CircleCheck,
  ClipboardList,
  Coins,
  Ellipsis,
  Eye,
  FileText,
  Flag,
  HardDrive,
  History,
  Hourglass,
  Inbox,
  Link2Off,
  ListChecks,
  Pin,
  Plug,
  Radio,
  Send,
  Target,
  Undo2,
  Users,
  type LucideIcon,
} from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { within } from "storybook/test";
import { Icon } from "../../icon";
import { IconButton } from "../../primitives/icon-button";
import {
  createToaster,
  Toast,
  ToastAction,
  ToastProgress,
  ToastRegion,
  ToastTitle,
} from "../../primitives/toast";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { WidgetFrame, type WidgetFrameDesktopSize } from "../widget-frame";
import { CardGrid, CardGridItem, type WidgetGridValue } from "../widget-grid";
import {
  WidgetGallery,
  WidgetGallerySuggestion,
  WidgetGalleryTemplates,
  type WidgetGalleryGroup,
  type WidgetGalleryTemplate,
} from "./index";
import styles from "./widget-gallery.stories.module.css";

const meta = {
  title: "Patterns/Widgets/WidgetGallery",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const spaces = [
  { id: "research", label: "Customer research" },
  { id: "crew", label: "Crew launch" },
  { id: "ops", label: "Ops & support" },
];
const longSpace = {
  id: "annual",
  label: "Müller GmbH Annual planning and operating budgets",
};
const longTitle = "Waiting on people who approve the annual operating budget";
const suggestion = {
  id: "knowledge-to-review",
  title: "Knowledge to review",
  icon: BookOpen,
  detail: "3 proposals wait on you.",
};
const entries = new Map<
  string,
  readonly [title: string, icon: LucideIcon, summary: string]
>([
  ["waiting-on-you", ["Waiting on you", Inbox, "8 wait on you."]],
  ["asked-by-you", ["Asked by you", Send, "6 wait on others."]],
  [
    "this-week",
    ["This week", CalendarDays, "4 deadlines. The first is today, by 5:00 PM."],
  ],
  [
    "waiting-on-people",
    ["Waiting on people", Users, "5 wait on people in Ops."],
  ],
  [
    "deadlines",
    ["Deadlines", Hourglass, "4 deadlines. The first is today, by 5:00 PM."],
  ],
  ["to-review", ["To review", Eye, "6 to review. Two wait on you."]],
  ["my-goals", ["My goals", Target, "1 of 2 on track. One is off track."]],
  ["goals", ["Goals", Target, "2 of 3 on track. One is off track."]],
  [
    "done-lately",
    ["Done lately", CheckCheck, "1 goal achieved. 4 results accepted."],
  ],
  [
    "latest-results",
    ["Latest results", FileText, "6 to review. Two wait on you."],
  ],
  [
    "returned-and-failed",
    ["Returned and failed", Undo2, "2 returned. 1 failed."],
  ],
  [
    "evidence-for-checks",
    ["Evidence for checks", CircleCheck, "3 checks have new evidence."],
  ],
  ["my-agents", ["My agents", Bot, "2 agents. Both wait on you."]],
  ["at-work-now", ["At work now", Activity, "2 agents working in Ops."]],
  ["live-now", ["Live now", Radio, "3 running. One asks you."]],
  ["agent-spend", ["Agent spend", Coins, "$38.10 today."]],
  [
    "since-you-looked",
    ["Since you looked", History, "19 changes in 3 spaces."],
  ],
  [
    "feed",
    [
      "Feed",
      ClipboardList,
      "Interview follow-up emails: 9 of 14 sent. Review calls are next.",
    ],
  ],
  [
    suggestion.id,
    [suggestion.title, suggestion.icon, "3 changes wait on you."],
  ],
  ["knowledge-health", ["Knowledge health", Flag, "6 entries, one to review."]],
  [
    "pinned",
    ["Pinned", Pin, "Vendor payments, Refund policy, Refunds batch 3"],
  ],
  ["get-started", ["Get started", ListChecks, "Paste the join prompt"]],
  [
    "connected-tools",
    ["Connected tools", Plug, "4 connected tools · 2 agents"],
  ],
  ["cant-open", ["Can't open", Link2Off, "5 reported · 3 access unknown"]],
  ["storage", ["Storage", HardDrive, "42 GB stored · 70% used"]],
]);

const groupData = [
  [
    "attention",
    "Attention",
    "What is waiting on me?",
    ["waiting-on-you", "asked-by-you", "this-week"],
    ["waiting-on-people", "deadlines", "to-review"],
  ],
  [
    "outcomes",
    "Outcomes",
    "Are my goals getting done?",
    ["my-goals", "done-lately", "latest-results"],
    ["goals", "latest-results", "returned-and-failed", "evidence-for-checks"],
  ],
  [
    "agents",
    "Agents",
    "What are my agents doing?",
    ["my-agents", "live-now", "agent-spend"],
    ["at-work-now", "live-now", "agent-spend"],
  ],
  [
    "catch-up",
    "Catch-up",
    "What changed while I was away?",
    ["since-you-looked", "feed"],
    ["since-you-looked", "feed"],
  ],
  [
    "knowledge",
    "Knowledge",
    "Is the knowledge I rely on sound?",
    [suggestion.id],
    ["knowledge-health"],
  ],
  [
    "shortcuts",
    "Shortcuts",
    "Where do I go next?",
    ["pinned", "get-started"],
    ["pinned"],
  ],
  [
    "upkeep",
    "Upkeep",
    "Is it sound and within its limits?",
    ["connected-tools", "cant-open", "storage"],
    ["cant-open", "storage"],
  ],
] as const;

function fixture(widgetId: string) {
  const entry = entries.get(widgetId);
  if (!entry)
    throw new Error(
      "Each catalog widget needs a fixture to render its preview.",
    );
  return entry;
}

function template(
  id: string,
  name: string,
  description: string,
  cells: readonly (readonly [id: string, size: WidgetFrameDesktopSize])[],
): WidgetGalleryTemplate {
  return {
    id,
    name,
    description,
    items: cells.map(([id, size]) => ({ id, size })),
  };
}

const leadGoals = template(
  "lead-goals",
  "Lead goals",
  "Track goals and budget",
  [
    ["my-goals", "L"],
    ["waiting-on-you", "M"],
    ["since-you-looked", "S"],
    ["agent-spend", "M"],
    ["done-lately", "S"],
  ],
);
const goalPush = template("goal-push", "Goal push", "Goals with deadlines", [
  ["goals", "L"],
  ["waiting-on-people", "M"],
  ["since-you-looked", "S"],
  ["deadlines", "M"],
  ["agent-spend", "S"],
  ["latest-results", "L"],
]);
const homeTemplates = [
  template("balanced", "Balanced", "A bit of everything", [
    ["waiting-on-you", "M"],
    ["this-week", "S"],
    ["my-goals", "M"],
    ["latest-results", "S"],
    ["my-agents", "M"],
    ["since-you-looked", "S"],
  ]),
  template("decide", "Decide", "Focus on answers", [
    ["waiting-on-you", "L"],
    ["this-week", "M"],
    ["since-you-looked", "S"],
    ["asked-by-you", "M"],
    ["latest-results", "S"],
  ]),
  leadGoals,
  template("run-agents", "Run agents", "Watch your agents work", [
    ["my-agents", "L"],
    ["live-now", "M"],
    ["waiting-on-you", "S"],
    ["latest-results", "M"],
    ["agent-spend", "S"],
  ]),
  template("follow-along", "Follow along", "Catch up at a glance", [
    ["since-you-looked", "L"],
    ["latest-results", "M"],
    ["this-week", "S"],
    ["done-lately", "L"],
  ]),
];
const overviewTemplates = [
  template("balanced", "Balanced", "For any purpose", [
    ["goals", "M"],
    ["deadlines", "S"],
    ["waiting-on-people", "M"],
    ["since-you-looked", "S"],
    ["at-work-now", "M"],
    ["feed", "S"],
  ]),
  goalPush,
  template("operations", "Operations", "Standing goals", [
    ["at-work-now", "L"],
    ["goals", "M"],
    ["returned-and-failed", "S"],
    ["agent-spend", "M"],
    ["latest-results", "S"],
  ]),
  template("knowledge-hub", "Knowledge hub", "Guidance others rely on", [
    ["knowledge-health", "L"],
    ["waiting-on-people", "M"],
    ["feed", "S"],
    ["pinned", "M"],
    ["latest-results", "S"],
  ]),
  template("showcase", "Showcase", "Followed by viewers", [
    ["latest-results", "L"],
    ["goals", "M"],
    ["deadlines", "S"],
    ["feed", "L"],
  ]),
];

const titleFor = (id: string) => fixture(id)[0];
const startOn = (template: WidgetGalleryTemplate): WidgetGridValue => ({
  templateId: template.id,
  items: template.items.map((item) => ({ ...item, key: item.id })),
});

function Summary({
  widgetId,
  scope,
}: {
  widgetId: string;
  scope?: readonly string[];
}) {
  const label = spaces
    .concat(longSpace)
    .find((space) => space.id === scope?.[0])?.label;
  const summary = fixture(widgetId)[2];
  return (
    <div className={styles.summary}>
      <p>
        <strong>
          {label && widgetId === "this-week"
            ? label === "Customer research"
              ? "2 deadlines in Ops."
              : `1 deadline in ${label}.`
            : summary}
        </strong>
      </p>
      {label && <p>Showing {label}</p>}
      {widgetId === "my-goals" && (
        <ul>
          <li>Crew launch</li>
          <li>Customer interview round</li>
        </ul>
      )}
      {widgetId === "waiting-on-you" && (
        <ul>
          <li>Refund order #4821 in full?</li>
          <li>Pay Tidewater Print for October?</li>
        </ul>
      )}
    </div>
  );
}

const registry = Object.fromEntries(
  [...entries].map(([id, [title, icon]]) => [id, { title, icon }]),
);

function renderCard(id: string, scope?: readonly string[], phone = false) {
  const entry = registry[id];
  if (!entry) return null;
  return (
    <div data-widget-card={id}>
      <WidgetFrame
        title={entry.title}
        icon={entry.icon}
        size={phone ? "phone" : "M"}
        headingLevel={2}
      >
        <Summary widgetId={id} scope={scope} />
      </WidgetFrame>
    </div>
  );
}

function groupsFor(
  context: "home" | "overview",
  long: boolean,
): WidgetGalleryGroup[] {
  return groupData.map(([id, title, question, home, overview]) => ({
    id,
    title,
    question,
    widgets: (context === "home" ? home : overview).map((id) => {
      const [title, icon] = fixture(id);
      const name = long && id === "asked-by-you" ? longTitle : title;
      return {
        id,
        title: name,
        description: fixture(id)[2],
        defaultSize: "M",
        renderPreview(scope) {
          return (
            <WidgetFrame
              title={name}
              icon={icon}
              size="S"
              headerActions={
                <IconButton icon={Ellipsis} label="Preview options" size="sm" />
              }
              seeAll={{ label: "See all", href: "#widget-list" }}
            >
              <Summary widgetId={id} scope={scope} />
            </WidgetFrame>
          );
        },
      };
    }),
  }));
}

function Layout({
  context = "home",
  long = false,
}: {
  context?: "home" | "overview";
  long?: boolean;
}) {
  const home = context === "home";
  const [value, setValue] = useState(() =>
    startOn(home ? leadGoals : goalPush),
  );
  const [suggVisible, setSuggVisible] = useState(true);
  const templates = home ? homeTemplates : overviewTemplates;
  const availableSpaces = long ? [...spaces, longSpace] : spaces;
  return (
    <main className={styles.board}>
      <WidgetGallery
        board={{
          value,
          add: (item) => {
            setValue((current) => ({
              ...current,
              items: [...current.items, { ...item, key: item.id }],
            }));
            return item.id;
          },
          remove: (key) => {
            setValue((current) => ({
              ...current,
              items: current.items.filter((item) => item.key !== key),
            }));
          },
          applyTemplate: (id) => {
            const template = templates.find((option) => option.id === id);
            if (template) setValue(startOn(template));
          },
          close: () => {},
        }}
        context={context}
        groups={groupsFor(context, long)}
        templates={templates}
        spaces={availableSpaces}
        suggestion={
          suggVisible
            ? {
                ...suggestion,
                onDismiss: () => {
                  setSuggVisible(false);
                },
              }
            : undefined
        }
      />
      <CardGrid count={value.items.length}>
        {value.items.map((item) => (
          <CardGridItem key={item.key}>
            {renderCard(item.id, item.scope)}
          </CardGridItem>
        ))}
      </CardGrid>
    </main>
  );
}

function SpaceChoices({
  long = false,
  presentation = "widget-picker",
}: {
  long?: boolean;
  presentation?: "widget-picker" | "template-picker";
}) {
  const [value, setValue] = useState<WidgetGridValue>(() => startOn(goalPush));
  const [picked, setPicked] = useState("");
  const groups = groupsFor("overview", long);
  if (long) {
    const first = groups[0];
    if (first) {
      const id = "long-catalog-choice";
      const title = "Regional field service reconciliation · ملفات الإطلاق";
      groups.unshift({
        id,
        title: "Regional operations",
        question: "Which handovers need the launch team?",
        widgets: [
          {
            id,
            title,
            defaultSize: "S",
            description:
              "Infrastructure and reconciliation over the last week.",
            renderPreview: () => (
              <WidgetFrame title={title} icon={ClipboardList} size="S">
                <p>Readiness checks for service operators</p>
              </WidgetFrame>
            ),
          },
        ],
      });
    }
  }
  return (
    <main className={styles.board}>
      <VisuallyHidden render={<h1 />}>Space layout</VisuallyHidden>
      {presentation === "widget-picker" && <h2>Add a widget</h2>}
      <WidgetGallery
        context="overview"
        presentation={presentation}
        groups={groups}
        templates={overviewTemplates}
        board={{
          value,
          add: (item) => {
            setValue((current) => ({
              ...current,
              items: [...current.items, { ...item, key: item.id }],
            }));
            setPicked(`${item.id} added`);
            return item.id;
          },
          remove: (key) => {
            setValue((current) => ({
              ...current,
              items: current.items.filter((item) => item.key !== key),
            }));
          },
          applyTemplate: (id) => {
            const template = overviewTemplates.find(
              (option) => option.id === id,
            );
            if (template) setValue(startOn(template));
            setPicked(template?.name ?? "");
          },
          close: () => {},
        }}
      />
      <p role="status">{picked}</p>
    </main>
  );
}

function GalleryToasts({
  toaster,
}: {
  toaster: ReturnType<typeof createToaster<ReactNode>>;
}) {
  return (
    <ToastRegion toaster={toaster} align="center">
      {() => (
        <Toast>
          <ToastTitle />
          <ToastAction>
            <span className={styles.undo}>
              <Icon icon={Undo2} />
              Undo
            </span>
          </ToastAction>
          <ToastProgress />
        </Toast>
      )}
    </ToastRegion>
  );
}

function TemplateChoices() {
  const [home, setHome] = useState(leadGoals.id);
  const [overview, setOverview] = useState(goalPush.id);
  return (
    <main className={styles.templateSpecimen}>
      <WidgetGalleryTemplates
        heading="Home"
        templates={homeTemplates}
        value={home}
        titleFor={titleFor}
        onSelect={(template) => {
          setHome(template.id);
        }}
      />
      <WidgetGalleryTemplates
        heading="A space's Overview"
        templates={overviewTemplates}
        value={overview}
        titleFor={titleFor}
        onSelect={(template) => {
          setOverview(template.id);
        }}
      />
    </main>
  );
}

function HomeSuggestion() {
  const [value, setValue] = useState(() => startOn(leadGoals));
  const [dismissed, setDismissed] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const [toaster] = useState(() => createToaster());
  const heading = useRef<HTMLHeadingElement>(null);
  const shown =
    !dismissed && !value.items.some((item) => item.id === suggestion.id);
  return (
    <main className={styles.phone}>
      <VisuallyHidden render={<h1 tabIndex={-1} ref={heading} />}>
        Home
      </VisuallyHidden>
      {shown && (
        <WidgetGallerySuggestion
          {...suggestion}
          onAdd={(event) => {
            if (event.detail === 0)
              heading.current?.focus({ preventScroll: true });
            setValue((current) => ({
              ...current,
              items: [
                { id: suggestion.id, size: "M", key: suggestion.id },
                ...current.items,
              ],
            }));
            setAnnouncement(`${suggestion.title} added to Home, first`);
            toaster(`Added ${suggestion.title} to Home`, {
              duration: 10000,
              action: {
                label: "Undo",
                onAction: () => {
                  setValue((current) => ({
                    ...current,
                    items: current.items.filter(
                      (item) => item.id !== suggestion.id,
                    ),
                  }));
                  setAnnouncement(`${suggestion.title} removed`);
                },
              },
            });
          }}
          onDismiss={(event) => {
            if (event.detail === 0)
              heading.current?.focus({ preventScroll: true });
            setDismissed(true);
            setAnnouncement(`${suggestion.title} won't be suggested again`);
          }}
        />
      )}
      <CardGrid count={value.items.length} phone>
        {value.items.map((item) => (
          <CardGridItem key={item.key}>
            {renderCard(item.id, item.scope, true)}
          </CardGridItem>
        ))}
      </CardGrid>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      <GalleryToasts toaster={toaster} />
    </main>
  );
}

const openGallery: NonNullable<Story["play"]> = async ({
  canvasElement,
  userEvent,
}) => {
  const open = within(canvasElement).queryByRole("button", {
    name: /^Add widget$/,
  });
  if (open) await userEvent.click(open);
};

export const HomePanel: Story = { render: () => <Layout />, play: openGallery };
export const ScopedAddition: Story = {
  render: () => <Layout />,
  play: async (context) => {
    await openGallery(context);
    const canvas = within(context.canvasElement);
    const filter = canvas.queryByRole("button", { name: "All spaces" });
    if (!filter) return;
    await context.userEvent.click(filter);
    await context.userEvent.click(
      await canvas.findByRole("menuitemradio", { name: "Customer research" }),
    );
    await context.userEvent.click(
      canvas.getByRole("button", { name: "Add This week to Home" }),
    );
  },
};
export const OverviewPanel: Story = {
  render: () => <Layout context="overview" />,
  play: openGallery,
};
export const Templates: Story = { render: () => <TemplateChoices /> };
export const SpaceCatalog: Story = {
  render: () => <SpaceChoices />,
};
export const LongSpaceCatalog: Story = {
  render: () => <SpaceChoices long />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const SpaceLayoutTemplates: Story = {
  render: () => <SpaceChoices presentation="template-picker" />,
};
export const Phone: Story = {
  render: () => <HomeSuggestion />,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const LongNames: Story = {
  render: () => <Layout long />,
  play: async (context) => {
    await openGallery(context);
    const canvas = within(context.canvasElement);
    const filter = canvas.queryByRole("button", { name: "All spaces" });
    if (!filter) return;
    await context.userEvent.click(filter);
    await context.userEvent.click(
      await canvas.findByRole("menuitemradio", { name: longSpace.label }),
    );
    context.canvasElement.ownerDocument.defaultView?.scrollTo(0, 0);
  },
};
