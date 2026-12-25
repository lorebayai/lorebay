import { foldLetters } from "../../format/search-text";
import { Copy, Search } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Button } from "../../primitives/button";
import { Input } from "../../primitives/input";
import { Kbd } from "../../primitives/kbd";
import { Skeleton } from "../../primitives/skeleton";
import { SlotPlaceholder } from "../../primitives/slot-placeholder";
import { StateChip } from "../../primitives/state-chip";
import { Tile } from "../../primitives/tile";
import { Breadcrumb } from "../breadcrumb";
import { FilterBar, type FilterSelections } from "../filter-bar";
import { GroupedList } from "../grouped-list";
import { SortControl } from "../sort-control";
import { ListPage } from "./list-page";
import styles from "./list-page-stories.module.css";

const groups = [
  "Waiting on people",
  "Failed or quiet",
  "Returned",
  "Working",
  "Planned",
  "Done · last 7 days",
] as const;

type Group = (typeof groups)[number];
type TaskState =
  "Waiting" | "Failed" | "Quiet" | "Returned" | "Working" | "Planned" | "Done";
type Task = {
  key: string;
  title: string;
  agent: string;
  state: TaskState;
  now: string;
  age: string;
  goal?: string;
  sponsor?: string;
};

const tasks: Task[] = [
  {
    key: "T-41",
    title: "Refunds batch 3",
    agent: "Harbor",
    state: "Working",
    now: "Matched 18 of 24 orders",
    age: "4 min",
  },
  {
    key: "T-29",
    title: "Crew launch preview",
    agent: "Harbor",
    state: "Failed",
    now: "Can't open crew-launch-preview.key",
    age: "1 d",
  },
  {
    key: "T-46",
    title: "Support macros",
    agent: "Tide",
    state: "Quiet",
    now: "Quiet for 6 h",
    age: "6 h",
  },
  {
    key: "T-47",
    title: "Interview follow-up emails",
    agent: "Harbor",
    state: "Working",
    now: "Sent 9 of 14",
    age: "20 min",
    goal: "Q4 customer stories",
  },
  {
    key: "T-48",
    title: "Book story review calls",
    agent: "Harbor",
    state: "Waiting",
    now: "Waiting on Miles: which customers go first?",
    age: "3 h",
    goal: "Q4 customer stories",
  },
  {
    key: "T-49",
    title: "Refunds batch 4",
    agent: "Harbor",
    state: "Planned",
    now: "Starts after T-41",
    age: "",
  },
  {
    key: "T-50",
    title: "Partner FAQ",
    agent: "Tide",
    state: "Done",
    now: "Answered 12 questions",
    age: "1 d",
  },
  {
    key: "T-51",
    title: "Refund email macros",
    agent: "Harbor",
    state: "Returned",
    now: "Miles returned v1: check answer 9 against the cap",
    age: "5 h",
  },
];

const worstAgents: Record<string, string> = {
  "T-47": "Invoice-reconciliation-eu-west",
  "T-48": "Quill",
  "T-49": "Scout",
};
const worstTasks: Task[] = [
  ...tasks.map((task) => ({
    ...task,
    agent: worstAgents[task.key] ?? task.agent,
  })),
  ...Array.from({ length: 12 }, (_, index): Task => ({
    key: `T-${String(55 + index)}`,
    title:
      index === 0
        ? "Reconcile October refunds for Tidewater Print and three partner accounts in the EU"
        : `Partner follow-up ${String(index)}`,
    agent: index % 3 === 2 ? "Tide" : "Harbor",
    state: "Working",
    now: index === 0 ? "Matched 41 of 96 orders" : "Reading the partner thread",
    age: `${String((index + 1) * 9)} min`,
  })),
];

const taskGroup: Record<TaskState, Group> = {
  Waiting: "Waiting on people",
  Failed: "Failed or quiet",
  Quiet: "Failed or quiet",
  Returned: "Returned",
  Working: "Working",
  Planned: "Planned",
  Done: "Done · last 7 days",
};

const filtersBy = [
  {
    label: "Agent",
    options: [
      "Harbor",
      "Tide",
      ...Object.values(worstAgents),
      "Relay",
      "Pilot",
      "Beacon",
      "Scout",
    ],
    value: (task: Task) => task.agent,
  },
  {
    label: "For",
    options: ["Elena"],
    value: (task: Task) => task.sponsor ?? "Elena",
  },
  {
    label: "Goal",
    options: ["Crew launch", "Q4 customer stories", "Customer interview round"],
    value: (task: Task) => task.goal,
  },
  {
    label: "Review",
    options: ["Returned", "To review"],
    value: (task: Task) => (task.state === "Returned" ? "Returned" : undefined),
  },
  {
    label: "State",
    options: groups,
    value: (task: Task) => taskGroup[task.state],
  },
];

function filteredTasks(
  source: readonly Task[],
  definitions: typeof filtersBy,
  filters: FilterSelections,
  query: string,
) {
  const needle = foldLetters(query).trim();
  return source.filter(
    (task) =>
      foldLetters(`${task.key} ${task.title}`).includes(needle) &&
      definitions.every(({ label, value }) => {
        const selected = filters[label];
        return !selected?.length || selected.includes(value(task) ?? "");
      }),
  );
}

function age(task: Task) {
  const [number, unit] = task.age.split(" ");
  const minutes = unit === "d" ? 1440 : unit === "h" ? 60 : 1;
  return task.age ? Number(number) * minutes : -1;
}

function taskNumber(task: Task) {
  return Number(task.key.slice(2));
}

const orders = [
  {
    label: "Newest first",
    value: "newest",
    compare: (a: Task, b: Task) => taskNumber(b) - taskNumber(a),
  },
  {
    label: "Oldest waiting first",
    value: "oldest",
    compare: (a: Task, b: Task) =>
      age(b) - age(a) || taskNumber(a) - taskNumber(b),
  },
  {
    label: "Recently changed",
    value: "changed",
    compare: (a: Task, b: Task) =>
      (a.age ? age(a) : Infinity) - (b.age ? age(b) : Infinity),
  },
  {
    label: "Title A to Z",
    value: "title",
    compare: (a: Task, b: Task) => a.title.localeCompare(b.title),
  },
] as const;
const defaultOrder = orders[1];

function SearchField({
  label,
  value,
  onChange,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  useEffect(() => {
    function shortcut(event: KeyboardEvent) {
      if (
        event.key === "/" &&
        !event.altKey &&
        !event.ctrlKey &&
        !event.metaKey &&
        !(
          event.target instanceof HTMLElement &&
          event.target.closest("input, textarea, select, [contenteditable]")
        ) &&
        ref.current?.getClientRects().length
      ) {
        event.preventDefault();
        ref.current.focus();
      }
    }
    window.addEventListener("keydown", shortcut);
    return () => {
      window.removeEventListener("keydown", shortcut);
    };
  }, []);
  return (
    <label className={styles.search}>
      <Icon icon={Search} className={styles.searchIcon} />
      <Input
        ref={ref}
        type="search"
        placeholder={label}
        aria-label={label}
        aria-keyshortcuts="/"
        value={value}
        onChange={(event) => {
          onChange(event.currentTarget.value);
        }}
      />
      <Kbd className={styles.searchKey} aria-hidden="true" hideOnTouch>
        /
      </Kbd>
    </label>
  );
}

const tone = {
  Waiting: "risk",
  Failed: "off",
  Quiet: "neutral",
  Returned: "risk",
  Working: "info",
  Planned: "neutral",
  Done: "on",
} as const;

function DemoTask({
  task,
  label,
  agent,
}: {
  task: Task;
  label?: ReactNode;
  agent?: ReactNode;
}) {
  const stateWord =
    task.state === "Waiting"
      ? "Waiting on Miles"
      : task.state === "Quiet"
        ? "Quiet for 6 h"
        : task.state;
  const line = task.now.startsWith(stateWord)
    ? task.now.slice(stateWord.length).replace(/^[: ]+/u, "")
    : task.now;
  return (
    <div className={styles.task}>
      <div className={styles.state}>
        {label ?? <StateChip tone={tone[task.state]}>{stateWord}</StateChip>}
      </div>
      <div className={styles.taskMain}>
        <div className={styles.taskTitle}>
          <span className={styles.taskKey}>{task.key}</span> {task.title}
        </div>
        <div className={styles.taskMeta}>
          {agent ?? (
            <>
              <Tile
                size="sm"
                letter={task.agent.charAt(0)}
                tone={task.agent === "Harbor" ? "tint-2" : "tint-1"}
              />
              <strong>{task.agent}</strong>
            </>
          )}
          {line && (
            <>
              <span aria-hidden="true">·</span>
              <span>{line.charAt(0).toUpperCase() + line.slice(1)}</span>
            </>
          )}
        </div>
      </div>
      <span className={styles.age}>{task.age}</span>
    </div>
  );
}

type TaskParts = {
  label?: (task: Task) => ReactNode;
  agent?: (task: Task) => ReactNode;
};

function TaskGroups({ rows, parts }: { rows: Task[]; parts?: TaskParts }) {
  return (
    <GroupedList
      className={styles.groups}
      role="region"
      aria-label="Grouped tasks"
      tabIndex={0}
      headingLevel={2}
      columns={
        <div className={styles.columns}>
          <span>State</span>
          <span>Task</span>
          <span>Age</span>
        </div>
      }
      groups={groups.map((group, index) => {
        const matches = rows.filter((task) => taskGroup[task.state] === group);
        const ordered = [
          ...matches.slice(0, 3),
          ...matches.slice(3).sort((a, b) => age(b) - age(a)),
        ];
        return {
          id: group,
          title: group,
          defaultOpen: index < 4,
          collapsedSummary:
            index === 4
              ? `${matches[0]?.agent ?? ""} ${String(matches.length)}`
              : index === 5
                ? `Show ${String(matches.length)}`
                : undefined,
          rows: ordered.map((task) => (
            <DemoTask
              key={task.key}
              task={task}
              label={parts?.label?.(task)}
              agent={parts?.agent?.(task)}
            />
          )),
        };
      })}
    />
  );
}

function TaskPlaceholders({ sample = false }: { sample?: boolean }) {
  return (
    <div
      className={sample ? styles.sample : undefined}
      role={sample ? "img" : undefined}
      aria-label={sample ? "Sample: what Tasks will hold" : undefined}
      aria-hidden={sample ? undefined : true}
    >
      {sample && <div className={styles.sampleLabel}>Sample</div>}
      {[1, 2, 3].map((row) => (
        <div key={row} className={styles.placeholder} aria-hidden="true">
          <Skeleton className={styles.placeholderChip} />
          <div className={styles.placeholderMain}>
            <Skeleton className={styles.placeholderTitle} />
            <div className={styles.placeholderDetails}>
              {sample && (
                <>
                  <Skeleton className={styles.placeholderTile} />
                  <Skeleton className={styles.placeholderAvatar} />
                </>
              )}
              <Skeleton className={styles.placeholderMeta} />
            </div>
          </div>
          <Skeleton className={styles.placeholderAge} />
        </div>
      ))}
    </div>
  );
}

export function GroupedExample({
  mode = "ready",
  worst = false,
  source: suppliedTasks,
  scope,
  parts,
  sample,
  promptAction,
}: {
  source?: readonly Task[];
  scope?: { name: string; path: string; address: string };
  mode?: "ready" | "empty" | "loading" | "filtered";
  worst?: boolean;
  parts?: TaskParts;
  sample?: ReactNode;
  promptAction?: ReactNode;
}) {
  const compact =
    typeof window !== "undefined" &&
    window.matchMedia("(width <= 640px)").matches;
  const [query, setQuery] = useState(
    mode === "filtered" && !compact ? "Missing refund" : "",
  );
  const [filters, setFilters] = useState<FilterSelections>(
    mode === "filtered" && compact
      ? { Agent: ["Tide"], State: ["Waiting on people"] }
      : {},
  );
  const [order, setOrder] = useState<string>(defaultOrder.value);
  const [page, setPage] = useState(1);
  const [copied, setCopied] = useState(false);
  const source = suppliedTasks ?? (worst ? worstTasks : tasks);
  const definitions = filtersBy.map((field) => {
    if (!suppliedTasks || !["Agent", "Goal", "For"].includes(field.label))
      return field;
    const values = source.flatMap((task) => field.value(task) ?? []);
    return { ...field, options: [...new Set(values)] };
  });
  const currentOrder =
    orders.find(({ value }) => value === order) ?? defaultOrder;
  const rows = filteredTasks(source, definitions, filters, query).sort(
    currentOrder.compare,
  );
  const filterFields = definitions.map(({ label, options, value }) => ({
    id: label,
    label,
    triggerLabel: label === "State" ? "More filters" : undefined,
    options: options.map((option) => ({
      value: option,
      count: source.filter((task) => value(task) === option).length,
    })),
  }));
  const desktopFields = filterFields.map((field) =>
    field.id === "Agent" && !worst
      ? { ...field, options: field.options.slice(0, 2) }
      : field,
  );
  const phoneFields = desktopFields
    .slice(0, 4)
    .map((field) =>
      field.id === "Agent"
        ? { ...field, options: field.options.slice(0, 2) }
        : field,
    );
  const filterLabels = {
    results: (count: number) =>
      `${count.toLocaleString()} ${count === 1 ? "task" : "tasks"}`,
    noMatches: "No tasks match",
  };
  const getResultCount = (next: FilterSelections) =>
    filteredTasks(source, definitions, next, query).length;
  const state =
    mode === "empty" || mode === "loading"
      ? mode
      : rows.length
        ? "ready"
        : "filtered";
  const total =
    !suppliedTasks &&
    worst &&
    !query.trim() &&
    !Object.values(filters).some((selected) => selected.length)
      ? 1284
      : rows.length;
  const pageSize = 50;
  const visibleRows = suppliedTasks
    ? rows.slice((page - 1) * pageSize, page * pageSize)
    : rows;
  function update(next: FilterSelections) {
    setFilters(next);
    setPage(1);
  }
  function search(next: string) {
    setQuery(next);
    setPage(1);
  }
  function clear() {
    update({});
    search("");
  }
  const selected = filters.State;
  const copy = promptAction ?? (
    <Button
      leadingIcon={Copy}
      successful={copied}
      successLabel="Copied"
      onClick={async () => {
        await navigator.clipboard.writeText(
          "List the current tasks in Ops and summarize what needs my attention.",
        );
        setCopied(true);
        window.setTimeout(() => {
          setCopied(false);
        }, 1200);
      }}
    >
      Copy a prompt for your agent
    </Button>
  );
  const shared = {
    title: "Tasks",
    breadcrumb: (
      <Breadcrumb
        ancestors={[
          {
            label: scope?.name ?? "Customer research",
            href: scope?.path ?? "/rowanfield/research",
          },
        ]}
        current="Tasks"
      />
    ),
    actions: copy,
    presets: {
      label: "Show",
      value: selected?.length === 1 ? (selected[0] ?? null) : null,
      items: groups.slice(0, 4).map((value) => ({
        value,
        label: `${String(source.filter((task) => taskGroup[task.state] === value).length)} ${value.toLowerCase()}`,
      })),
      onValueChange: (value: string | null) => {
        update({ ...filters, State: value == null ? [] : [value] });
      },
    },
    filters: (
      <FilterBar
        fields={desktopFields}
        value={filters}
        onValueChange={update}
        search={{ label: "Search tasks", value: query, onChange: search }}
        getResultCount={getResultCount}
        labels={filterLabels}
      />
    ),
    sort: (
      <SortControl
        options={orders}
        value={currentOrder.value}
        presentation="popover"
        onValueChange={(next) => {
          setOrder(next);
          setPage(1);
        }}
      />
    ),
    compactFilters: (
      <FilterBar
        variant="staged"
        fields={phoneFields}
        selectionOnlyFields={desktopFields.slice(4)}
        value={filters}
        onValueChange={update}
        getResultCount={getResultCount}
        labels={filterLabels}
      />
    ),
  };
  const params = new URLSearchParams();
  if (query.trim()) params.set("q", query.trim().toLowerCase());
  if (currentOrder.value !== defaultOrder.value)
    params.set("sort", currentOrder.value);
  return (
    <main className={styles.example}>
      <p className={styles.address} aria-label="Task list address">
        {scope?.address ?? "lorebay.example.com/rowanfield/research/tasks"}
        {params.size > 0 ? `?${params.toString()}` : ""}
      </p>
      <div className={styles.frame}>
        {state === "empty" ? (
          <ListPage {...shared} state={state}>
            <div className={styles.empty}>
              {sample ?? <TaskPlaceholders sample />}
              <p>Agents add tasks as they work.</p>
              <div className={styles.emptyAction}>{copy}</div>
            </div>
          </ListPage>
        ) : state === "loading" ? (
          <ListPage {...shared} state={state} loadingLabel="Loading tasks">
            <TaskPlaceholders />
          </ListPage>
        ) : (
          <ListPage
            {...shared}
            state={state}
            pagination={{
              labels: {
                pages: "Pages",
                previous: "Previous",
                next: "Next",
                range: (range, total) => `Showing ${range} of ${total} tasks`,
                empty: "No tasks",
              },
              page,
              pageSize,
              total,
              onPageChange: setPage,
            }}
          >
            {state === "filtered" ? (
              <div className={styles.noMatches}>
                <p>No tasks match these filters</p>
                <p>
                  <span className={styles.mono}>{source.length}</span> hidden by
                  filters ·{" "}
                  <button
                    type="button"
                    className={styles.textButton}
                    onClick={clear}
                  >
                    Clear filters
                  </button>
                </p>
              </div>
            ) : null}
            <div hidden={state === "filtered"}>
              <TaskGroups rows={visibleRows} parts={parts} />
            </div>
          </ListPage>
        )}
      </div>
    </main>
  );
}

const members = [
  { name: "Jordan Ellis", email: "jordan@rowanfield.example", role: "Admin" },
  { name: "Elena Ortiz", email: "elena@rowanfield.example", role: "Member" },
  { name: "Alex Novak", email: "alex@rowanfield.example", role: "Admin" },
  {
    name: "Dana Brooks",
    email: "dana@rowanfield.example",
    role: "Member",
  },
  { name: "Priya Nair", email: "priya@rowanfield.example", role: "Member" },
  { name: "Miles Carter", email: "miles@rowanfield.example", role: "Member" },
];
const admins = members.filter(({ role }) => role === "Admin");

export function TabbedExample({
  defaultValue = "members",
}: {
  defaultValue?: string;
}) {
  const [query, setQuery] = useState("");
  const tabs = [
    { value: "members", label: "Members", count: 18, people: members },
    { value: "admins", label: "Admins", count: admins.length, people: admins },
  ].map(({ value, label, count, people }) => {
    const needle = foldLetters(query).trim();
    const rows = people.filter(({ name, email }) =>
      foldLetters(`${name} ${email}`).includes(needle),
    );
    const content = rows.length ? (
      <>
        <ul className={styles.people} role="list">
          {rows.map(({ name, email, role }) => (
            <li className={styles.person} key={email}>
              <Avatar aria-hidden="true">
                <AvatarFallback>{name.charAt(0)}</AvatarFallback>
              </Avatar>
              <div>
                <div className={styles.personName}>{name}</div>
                <div className={styles.email}>{email}</div>
              </div>
              <div className={styles.role}>{role}</div>
            </li>
          ))}
        </ul>
        {value === "members" && !needle && (
          <p className={styles.crop}>
            Showing {rows.length} of {count}
          </p>
        )}
      </>
    ) : (
      <p className={styles.crop} role="status">
        No one matches “{query}”
      </p>
    );
    return { value, label, count, content };
  });
  return (
    <main className={styles.example}>
      <div className={styles.tabbedFrame}>
        <ListPage
          variant="tabbed"
          title="Members"
          breadcrumb={
            <Breadcrumb
              ancestors={[{ label: "Rowanfield", href: "/rowanfield" }]}
              current="Members"
            />
          }
          actions={<SlotPlaceholder name="membersHeader" />}
          search={
            <SearchField
              label="Search members"
              value={query}
              onChange={setQuery}
            />
          }
          tabsLabel="Members"
          defaultValue={defaultValue}
          tabs={tabs}
        />
      </div>
    </main>
  );
}
