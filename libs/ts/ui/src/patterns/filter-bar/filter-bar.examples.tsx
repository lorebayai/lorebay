import { foldLetters } from "../../format/search-text";
import { ListChecks } from "lucide-react";
import { useState, type ReactNode } from "react";
import { useOverflowProps } from "../../styles/overflow";
import { Card } from "../../primitives/card";
import { StateChip } from "../../primitives/state-chip";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { EmptyState } from "../empty-state";
import { FilterBar, type FilterField, type FilterSelections } from "./index";
import styles from "./filter-bar-stories.module.css";

const tasks = [
  {
    key: "T-41",
    title: "Refunds batch 3",
    state: "Working",
    agent: "Harbor",
    now: "Matched 18 of 24 orders",
    age: "4 min",
  },
  {
    key: "T-29",
    title: "Crew launch preview",
    state: "Failed",
    agent: "Harbor",
    now: "Can’t open crew-launch-preview.key",
    age: "1 d",
  },
  {
    key: "T-46",
    title: "Support macros",
    state: "Quiet",
    agent: "Tide",
    now: "Quiet for 6 h",
    age: "6 h",
  },
  {
    key: "T-47",
    title: "Interview follow-up emails",
    state: "Working",
    agent: "Harbor",
    now: "Sent 9 of 14",
    age: "20 min",
    goal: "Q4 customer stories",
  },
  {
    key: "T-48",
    title: "Book story review calls",
    state: "Waiting",
    agent: "Harbor",
    now: "Which customers go first?",
    age: "3 h",
    goal: "Q4 customer stories",
  },
  {
    key: "T-49",
    title: "Refunds batch 4",
    state: "Planned",
    agent: "Harbor",
    now: "Starts after T-41",
    age: "",
  },
  {
    key: "T-50",
    title: "Partner FAQ",
    state: "Done",
    agent: "Tide",
    now: "Answered 12 questions",
    age: "1 d",
  },
  {
    key: "T-51",
    title: "Refund email macros",
    state: "Returned",
    agent: "Harbor",
    now: "Miles returned v1: check answer 9 against the cap",
    age: "5 h",
  },
] as const;

type Task = {
  key: string;
  title: string;
  state: (typeof tasks)[number]["state"];
  agent: string;
  now: string;
  age: string;
  goal?: string;
  sponsor?: string;
};
const longName = "Invoice-reconciliation-eu-west";
const worstAgents: Record<string, string> = {
  "T-47": longName,
  "T-48": "Quill",
  "T-49": "Scout",
};
const worstTasks: Task[] = tasks.map((task) => ({
  ...task,
  agent: worstAgents[task.key] ?? task.agent,
}));

const definitions = [
  {
    id: "agent",
    label: "Agent",
    options: ["Harbor", "Tide"],
    of: (task: Task) => task.agent,
  },
  {
    id: "for",
    label: "For",
    options: ["Elena"],
    of: (task: Task) => task.sponsor ?? "Elena",
  },
  {
    id: "goal",
    label: "Goal",
    options: ["Crew launch", "Q4 customer stories", "Customer interview round"],
    of: (task: Task) => task.goal ?? "",
  },
  {
    id: "review",
    label: "Review",
    options: ["Returned", "To review"],
    of: (task: Task) => (task.state === "Returned" ? "Returned" : ""),
  },
  {
    id: "state",
    label: "State",
    triggerLabel: "More filters",
    options: [
      "Waiting on people",
      "Failed or quiet",
      "Returned",
      "Working",
      "Planned",
      "Done",
    ],
    of: (task: Task) => {
      if (task.state === "Waiting") return "Waiting on people";
      if (task.state === "Quiet" || task.state === "Failed")
        return "Failed or quiet";
      return task.state;
    },
  },
];

const labels = {
  results: (count: number) =>
    `${count.toLocaleString()} ${count === 1 ? "task" : "tasks"}`,
  noMatches: "No tasks match",
};
const views = {
  demo: { agent: ["Harbor"] },
  worst: { agent: [longName] },
  empty: { agent: ["Tide"], goal: ["Crew launch"] },
  staged: { agent: ["Harbor"], for: ["Elena"] },
} satisfies Record<string, FilterSelections>;

const tones = {
  Working: "info",
  Waiting: "neutral",
  Failed: "off",
  Quiet: "neutral",
  Planned: "neutral",
  Done: "on",
  Returned: "risk",
} as const;

export type FilterExampleProps = {
  source?: readonly Task[];
  scenario?: keyof typeof views;
  defaultOpen?: boolean;
  initialFilters?: FilterSelections;
  address?: string;
  emptyGoal?: string;
  triggerLabel?: string;
  parts?: {
    status: (task: Task) => ReactNode;
    agent: (task: Task) => ReactNode;
  };
};

export function FilterExample({
  scenario = "demo",
  source: sample,
  initialFilters,
  address = "lorebay.example.com/rowanfield/research/tasks",
  emptyGoal,
  defaultOpen,
  triggerLabel,
  parts,
}: FilterExampleProps) {
  const [filters, setFilters] = useState<FilterSelections>(
    initialFilters ?? views[scenario],
  );
  const [query, setQuery] = useState("");
  const scrollingAddress = useOverflowProps("inline");
  const worst = scenario === "worst";
  const staged = scenario === "staged";
  const source = sample ?? (worst ? worstTasks : tasks);
  const allFields: FilterField[] = definitions.map(
    ({ id, label, triggerLabel, options, of }) => ({
      id,
      label,
      triggerLabel,
      options: (sample && (id === "agent" || id === "goal" || id === "for")
        ? [
            ...new Set([
              ...source.map(of).filter(Boolean),
              ...(id === "goal" && emptyGoal ? [emptyGoal] : []),
            ]),
          ]
        : id === "agent" && worst
          ? [
              ...options,
              longName,
              "Quill",
              "Scout",
              "Relay",
              "Pilot",
              "Beacon",
              "Scout",
            ]
          : options
      ).map((value) => ({
        value,
        count: source.filter((task) => of(task) === value).length,
      })),
    }),
  );
  function matching(value: FilterSelections) {
    const needle = foldLetters(query).trim();
    return source.filter(
      (task) =>
        foldLetters(`${task.key} ${task.title}`).includes(needle) &&
        definitions.every(
          ({ id, of }) => !value[id]?.length || value[id].includes(of(task)),
        ),
    );
  }
  const rows = matching(filters);
  const total = worst && !sample ? 1284 : source.length;
  const hidden = total - rows.length;
  const filtered =
    Boolean(query.trim()) ||
    Object.values(filters).some((selection) => selection.length > 0);
  const clear = (
    <button
      type="button"
      className={styles.clear}
      onClick={() => {
        setQuery("");
        setFilters({});
      }}
    >
      Clear filters
    </button>
  );
  const filtersAndRows = (
    <>
      {staged ? (
        <FilterBar
          variant="staged"
          triggerLabel={triggerLabel}
          fields={allFields.slice(0, 4)}
          value={filters}
          onValueChange={setFilters}
          getResultCount={(value) => matching(value).length}
          labels={labels}
          defaultOpen={defaultOpen}
        />
      ) : (
        <FilterBar
          fields={allFields}
          value={filters}
          onValueChange={setFilters}
          search={{ label: "Search tasks", value: query, onChange: setQuery }}
          getResultCount={(value) => matching(value).length}
          labels={labels}
        />
      )}
      {rows.length > 0 ? (
        <>
          <ul className={styles.rows}>
            {rows.map((task) => (
              <li className={styles.row} key={task.key}>
                <span className={styles.status}>
                  {parts?.status(task) ?? (
                    <StateChip tone={tones[task.state]}>
                      {task.state === "Waiting"
                        ? "Waiting on Miles"
                        : task.state}
                    </StateChip>
                  )}
                </span>
                <span className={styles.summary}>
                  <span className={styles.title}>
                    <span className={styles.taskKey}>{task.key}</span>{" "}
                    {task.title}
                  </span>
                  <span className={styles.byline}>
                    {parts?.agent(task) ?? (
                      <>
                        <Tile
                          size="xs"
                          tone="tint-3"
                          letter={task.agent.charAt(0)}
                        />{" "}
                        <strong>{task.agent}</strong>
                      </>
                    )}
                    <span className={styles.note}>· {task.now}</span>
                  </span>
                </span>
                <span className={styles.mono}>{task.age}</span>
              </li>
            ))}
          </ul>
          {filtered && hidden > 0 && (
            <p className={styles.hidden}>
              <span className={styles.mono}>
                {hidden.toLocaleString("en-US")}
              </span>{" "}
              hidden by filters · {clear}
            </p>
          )}
        </>
      ) : (
        <EmptyState
          reason="filtered"
          placement="inline"
          title="No tasks match these filters"
          description={
            <>
              <span className={styles.mono}>
                {hidden.toLocaleString("en-US")}
              </span>{" "}
              hidden by filters
            </>
          }
          action={clear}
        />
      )}
    </>
  );

  const params = new URLSearchParams();
  if (query.trim()) params.set("q", query.trim().toLowerCase());

  return staged ? (
    <main className={styles.phone}>
      <h2>Tasks</h2>
      {filtersAndRows}
    </main>
  ) : (
    <main className={styles.stage}>
      <p
        className={styles.address}
        aria-label="Task list address"
        {...scrollingAddress}
      >
        {address}
        {params.size > 0 ? `?${params.toString()}` : ""}
      </p>
      <Tray aria-labelledby="filter-example-tasks">
        <TrayHeader
          icon={ListChecks}
          heading={<h2 id="filter-example-tasks">Tasks</h2>}
          actions={
            <span className={styles.mono}>
              {total.toLocaleString("en-US")} tasks
            </span>
          }
        />
        <Card size="tight">{filtersAndRows}</Card>
      </Tray>
    </main>
  );
}

const longDepartment = "Field Operations and Customer Enablement";
const choiceFields: FilterField[] = [
  {
    id: "department",
    label: "Department",
    single: true,
    options: [
      longDepartment,
      "Accounting",
      "Brand",
      "Customer Research",
      "Engineering",
      "Finance",
      "Manufacturing",
      "Partnerships",
      "Recruiting",
      "Retail",
      "Security",
      "Support",
      "Web",
    ].map((value) => ({ value })),
  },
  {
    id: "location",
    label: "Location",
    single: true,
    options: ["Berlin", "London", "Remote"].map((value) => ({ value })),
  },
];

export function SingleChoiceExample({ staged }: { staged?: boolean }) {
  const [value, setValue] = useState<FilterSelections>({
    department: [longDepartment],
  });
  const shared = {
    fields: choiceFields,
    value,
    onValueChange: setValue,
  };
  return (
    <main className={staged ? styles.phone : styles.stage}>
      <h2>Directory</h2>
      {staged ? (
        <FilterBar variant="staged" defaultOpen {...shared} />
      ) : (
        <FilterBar {...shared} />
      )}
    </main>
  );
}
