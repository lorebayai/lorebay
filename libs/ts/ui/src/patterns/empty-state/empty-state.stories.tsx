import type { Meta, StoryObj } from "@storybook/react-vite";
import { Check, Coins, Copy, Folder, Inbox, ListChecks, X } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Link } from "../../primitives/link";
import { FirstUseExample } from "./empty-state.examples";
import { StateChip, type StateChipTone } from "../../primitives/state-chip";
import { Tray, TrayHeader } from "../../primitives/tray";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { EmptyState, type EmptyStateProps } from "./empty-state";
import styles from "./empty-state-stories.module.css";

const meta = {
  title: "Patterns/EmptyState",
  component: EmptyState,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
  args: {
    title: null,
    description: "Agents add tasks as they work.",
    action: <Button leadingIcon={Copy}>Copy a prompt for your agent</Button>,
  },
} satisfies Meta<typeof EmptyState>;

export default meta;
type Story = StoryObj<typeof meta>;

const sampleLineWidths = ["62%", "44%", "74%"];

function Sample() {
  return (
    <div
      className={styles.sample}
      role="img"
      aria-label="Sample: what Tasks will hold"
    >
      <p className={styles.sampleLabel} aria-hidden="true">
        Sample
      </p>
      <div aria-hidden="true">
        {sampleLineWidths.map((width) => (
          <div className={styles.previewRow} key={width}>
            <span className={styles.statusShape} />
            <div className={styles.previewText}>
              <span className={styles.titleShape} style={{ width }} />
              <div className={styles.previewDetail}>
                <span className={styles.agentShape} />
                <span className={styles.personShape} />
                <span className={styles.detailShape} />
              </div>
            </div>
            <span className={styles.ageShape} />
          </div>
        ))}
      </div>
    </div>
  );
}

export const FirstUse: Story = {
  render: (args) => <FirstUseExample {...args} sample={<Sample />} />,
};

export const FirstUseLoading: Story = {
  render: (args) => (
    <FirstUseExample {...args} sample={<Sample />} initialState="loading" />
  ),
};

function SealFrame({ children }: { children: ReactNode }) {
  return (
    <div className={styles.sealFrame} data-testid="empty-state-preview">
      <nav className={styles.crumb} aria-label="Breadcrumb">
        <span aria-current="page">Spaces</span>
      </nav>
      {children}
    </div>
  );
}

export const SealMoment: Story = {
  args: {
    reason: "seal",
    title: "You're not in a space yet",
    description:
      "Spaces hold the goals, tasks and Knowledge a team shares with its agents.",
    action: <Button variant="primary">Browse spaces</Button>,
  },
  render: (args) => (
    <SealFrame>
      <EmptyState {...args} />
    </SealFrame>
  ),
};

export const ListCouldNotLoad: Story = {
  ...SealMoment,
  args: {
    ...SealMoment.args,
    sealPose: "error",
    title: "The Inbox couldn’t load",
    description: "Try again to see what is waiting.",
    action: (
      <Button variant="primary" size="lg">
        Try again
      </Button>
    ),
  },
};

const filterLabels = ["Agent: Tide", "Review: Returned"];
const tasks = [
  [
    "T-41",
    "Refunds batch 3",
    "Working",
    "Harbor",
    "Matched 18 of 24 orders",
    "4 min",
  ],
  ["T-46", "Support macros", "Quiet for 6 h", "Tide", "", "6 h"],
  [
    "T-47",
    "Interview follow-up emails",
    "Working",
    "Harbor",
    "Sent 9 of 14",
    "20 min",
  ],
  [
    "T-48",
    "Book story review calls",
    "Waiting on Miles",
    "Harbor",
    "Which customers go first?",
    "3 h",
  ],
  ["T-49", "Refunds batch 4", "Planned", "Harbor", "Starts after T-41", ""],
  ["T-50", "Partner FAQ", "Done", "Tide", "Answered 12 questions", "1 d"],
  [
    "T-51",
    "Refund email macros",
    "Returned",
    "Harbor",
    "Miles returned v1: check answer 9 against the cap",
    "5 h",
  ],
  [
    "T-52",
    "Holiday returns",
    "Working",
    "Harbor",
    "Reading the returns window",
    "1 min",
  ],
] as const;

const statusTones = {
  Working: "info",
  "Quiet for 6 h": "neutral",
  "Waiting on Miles": "neutral",
  Planned: "neutral",
  Done: "on",
  Returned: "risk",
} satisfies Record<(typeof tasks)[number][2], StateChipTone>;

function FilterExample(args: EmptyStateProps) {
  const [filters, setFilters] = useState(filterLabels);
  const [leaving, setLeaving] = useState<string[]>([]);
  const filterButtons = useRef(new Map<string, HTMLButtonElement>());
  const results = useRef<HTMLUListElement>(null);
  const isFiltered = filters.length > 0;

  useLayoutEffect(() => {
    if (!isFiltered) results.current?.focus();
  }, [isFiltered]);

  useLayoutEffect(() => {
    let active = true;
    for (const filter of leaving) {
      const chip = filterButtons.current.get(filter)?.parentElement;
      const animations = chip?.getAnimations() ?? [];
      void Promise.allSettled(
        animations.map((animation) => animation.finished),
      ).then(() => {
        if (!active) return;
        setFilters((labels) => labels.filter((label) => label !== filter));
        setLeaving((labels) => labels.filter((label) => label !== filter));
      });
    }
    return () => {
      active = false;
    };
  }, [leaving]);

  function remove(filter: string) {
    const remaining = filters.filter(
      (label) => label !== filter && !leaving.includes(label),
    );
    const next = remaining[0];
    if (next) filterButtons.current.get(next)?.focus();
    setLeaving((labels) => [...labels, filter]);
  }

  function clearFilters() {
    setLeaving([]);
    setFilters([]);
  }

  return (
    <Tray className={styles.filteredFrame} data-testid="empty-state-preview">
      <TrayHeader icon={ListChecks} heading={<h2>Tasks</h2>} />
      <Card className={styles.filteredCard} size="tight">
        {isFiltered && (
          <div
            className={styles.filters}
            aria-label="Active filters"
            role="group"
          >
            {filters.map((filter) => (
              <span
                className={styles.filter}
                key={filter}
                data-leaving={leaving.includes(filter) ? "" : undefined}
              >
                {filter}
                <IconButton
                  ref={(button) => {
                    if (button) filterButtons.current.set(filter, button);
                    else filterButtons.current.delete(filter);
                  }}
                  icon={X}
                  label={`Remove filter ${filter}`}
                  className={styles.removeFilter}
                  disabled={leaving.includes(filter)}
                  onClick={() => {
                    remove(filter);
                  }}
                />
              </span>
            ))}
          </div>
        )}
        {isFiltered ? (
          <EmptyState
            {...args}
            action={
              <Link
                render={<button type="button" />}
                className={styles.clearFilters}
                onClick={clearFilters}
              >
                Clear filters
              </Link>
            }
          />
        ) : (
          <ul
            className={styles.results}
            ref={results}
            tabIndex={-1}
            aria-label="Tasks"
          >
            {tasks.map(([key, title, status, agent, detail, age]) => (
              <li className={styles.result} key={key}>
                <StateChip
                  className={styles.resultStatus}
                  tone={statusTones[status]}
                  leading={
                    status === "Waiting on Miles" ? (
                      <Avatar size="sm" aria-hidden="true">
                        <AvatarFallback>L</AvatarFallback>
                      </Avatar>
                    ) : undefined
                  }
                >
                  {status}
                </StateChip>
                <div className={styles.resultTitle}>
                  <p>
                    <span className={styles.mono}>{key}</span> {title}
                  </p>
                  <p className={styles.resultDetail}>
                    {agent}
                    {detail && ` · ${detail}`}
                  </p>
                </div>
                <span className={styles.mono}>{age}</span>
              </li>
            ))}
          </ul>
        )}
        <VisuallyHidden role="status">
          {!isFiltered &&
            `Filters cleared. ${String(tasks.length)} tasks shown.`}
        </VisuallyHidden>
      </Card>
    </Tray>
  );
}

export const HiddenByFilters: Story = {
  args: {
    reason: "filtered",
    placement: "inline",
    title: "No tasks match these filters",
    description: (
      <>
        <span className={styles.count}>8</span> hidden by filters
      </>
    ),
  },
  render: (args) => <FilterExample {...args} />,
};

const widgets = [
  {
    heading: "Requests",
    headingIcon: Inbox,
    icon: Check,
    title: "Nothing waits on you",
  },
  {
    heading: "Files",
    headingIcon: Folder,
    icon: Folder,
    title: "No files yet",
  },
  {
    heading: "Spend",
    headingIcon: Coins,
    icon: Coins,
    title: "Nothing spent in November",
  },
];

export const Widget: Story = {
  args: { reason: "widget", placement: "inline", description: null },
  render: (args) => (
    <div className={styles.widgets} data-testid="empty-state-preview">
      {widgets.map(({ heading, headingIcon, icon, title }) => (
        <Tray key={heading}>
          <TrayHeader icon={headingIcon} heading={<h2>{heading}</h2>} />
          <Card className={styles.widgetCard} size="tight">
            <EmptyState {...args} title={title} icon={icon} />
          </Card>
        </Tray>
      ))}
    </div>
  ),
};

export const LongContent: Story = {
  ...SealMoment,
  args: {
    ...SealMoment.args,
    title:
      "You're not in Rowanfield Dispatch Reliability and Incident Response yet",
    description:
      "Ask to join rowanfield-infrastructure-and-incident-response-documentation-and-guides to see the goals, tasks and Knowledge this team shares with its agents.",
    action: (
      <Button variant="primary">
        Browse spaces for Dispatch Reliability and Incident Response
      </Button>
    ),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Disabled: Story = {
  ...FirstUse,
  args: {
    action: (
      <Button disabled leadingIcon={Copy}>
        Copy a prompt for your agent
      </Button>
    ),
  },
};
