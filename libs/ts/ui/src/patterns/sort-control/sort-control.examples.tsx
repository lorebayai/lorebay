import { ListChecks } from "lucide-react";
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Card } from "../../primitives/card";
import { Tray, TrayHeader } from "../../primitives/tray";
import { SortControl } from "./sort-control";
import styles from "./sort-control-stories.module.css";

const orders = [
  { value: "newest", label: "Newest first" },
  { value: "oldest", label: "Oldest waiting first" },
  { value: "changed", label: "Recently changed" },
  { value: "title", label: "Title A to Z" },
] as const;

export type SortStoryTask = {
  key: string;
  title: string;
  agent: string;
  age: string;
  state:
    | "Failed"
    | "Quiet"
    | "Returned"
    | "Waiting"
    | "Working"
    | "Planned"
    | "Done";
  detail: string;
};

const tasks: SortStoryTask[] = [
  {
    key: "T-41",
    title: "Refunds batch 3",
    agent: "Harbor",
    age: "4 min",
    state: "Working",
    detail: "Matched 18 of 24 orders",
  },
  {
    key: "T-29",
    title: "Crew launch preview",
    agent: "Harbor",
    age: "1 d",
    state: "Failed",
    detail: "Can't open crew-launch-preview.key",
  },
  {
    key: "T-46",
    title: "Support macros",
    agent: "Tide",
    age: "6 h",
    state: "Quiet",
    detail: "",
  },
  {
    key: "T-47",
    title: "Interview follow-up emails",
    agent: "Harbor",
    age: "20 min",
    state: "Working",
    detail: "Sent 9 of 14",
  },
  {
    key: "T-48",
    title: "Book story review calls",
    agent: "Harbor",
    age: "3 h",
    state: "Waiting",
    detail: "Which customers go first?",
  },
  {
    key: "T-49",
    title: "Refunds batch 4",
    agent: "Harbor",
    age: "",
    state: "Planned",
    detail: "Starts after T-41",
  },
  {
    key: "T-50",
    title: "Partner FAQ",
    agent: "Tide",
    age: "1 d",
    state: "Done",
    detail: "Answered 12 questions",
  },
  {
    key: "T-51",
    title: "Refund email macros",
    agent: "Harbor",
    age: "5 h",
    state: "Returned",
    detail: "Miles returned v1: check answer 9 against the cap",
  },
];

const elapsed = (age: string) => {
  const [amount, unit] = age.split(" ");
  return amount
    ? Number(amount) * (unit === "d" ? 1440 : unit === "h" ? 60 : 1)
    : -1;
};

const closed = (task: SortStoryTask) =>
  task.state === "Done" ? 2 : task.state === "Planned" ? 1 : 0;

const taskNumber = (task: SortStoryTask) => Number(task.key.slice(2));

const compareTasks = {
  newest: (a: SortStoryTask, b: SortStoryTask) => taskNumber(b) - taskNumber(a),
  oldest: (a: SortStoryTask, b: SortStoryTask) =>
    closed(a) - closed(b) ||
    elapsed(b.age) - elapsed(a.age) ||
    taskNumber(a) - taskNumber(b),
  changed: (a: SortStoryTask, b: SortStoryTask) =>
    (a.age ? elapsed(a.age) : Infinity) - (b.age ? elapsed(b.age) : Infinity),
  title: (a: SortStoryTask, b: SortStoryTask) => a.title.localeCompare(b.title),
};

function useRowReorder() {
  const list = useRef<HTMLUListElement>(null);
  const previous = useRef<ReadonlyMap<HTMLElement, number> | null>(null);

  function measureRows() {
    if (!list.current) return;
    const duration = getComputedStyle(list.current).getPropertyValue(
      "--sort-control-reorder-duration",
    );
    if (!Number.parseFloat(duration)) return;
    previous.current = new Map(
      Array.from(
        list.current.querySelectorAll<HTMLElement>(":scope > li"),
        (row) => [row, row.getBoundingClientRect().top],
      ),
    );
  }

  useLayoutEffect(() => {
    const before = previous.current;
    previous.current = null;
    if (!before || !list.current) return;

    const rows = list.current.querySelectorAll<HTMLElement>(":scope > li");
    for (const row of rows) row.dataset.reorderStart = "";
    const positions = Array.from(rows, (row) => {
      const top = row.getBoundingClientRect().top;
      return { row, offset: (before.get(row) ?? top) - top };
    });
    for (const { row, offset } of positions) {
      if (!offset) continue;
      row.style.setProperty(
        "--sort-control-reorder-transform",
        `translateY(${String(offset)}px)`,
      );
    }
    // Commit the inverted positions before transitioning to the sorted layout.
    list.current.getBoundingClientRect();
    for (const row of rows) {
      delete row.dataset.reorderStart;
      row.style.removeProperty("--sort-control-reorder-transform");
    }
  });

  return { list, measureRows };
}

export function NamedExample({
  phone,
  defaultOpen,
  disabled,
  source = tasks,
  renderStatus = (task) =>
    task.state === "Quiet"
      ? "Quiet for 6 h"
      : task.state === "Waiting"
        ? "Waiting on Miles"
        : task.state,
  renderAgent,
}: {
  phone?: boolean;
  defaultOpen?: boolean;
  disabled?: boolean;
  source?: readonly SortStoryTask[];
  renderStatus?: (task: SortStoryTask) => ReactNode;
  renderAgent?: (task: SortStoryTask) => ReactNode;
}) {
  const [value, setValue] =
    useState<(typeof orders)[number]["value"]>("oldest");
  const [announcement, setAnnouncement] = useState("");
  const { list, measureRows } = useRowReorder();

  const trigger = (
    <SortControl
      value={value}
      options={orders}
      size={phone ? "phone" : "sm"}
      presentation={phone ? "sheet" : "popover"}
      defaultOpen={defaultOpen}
      disabled={disabled}
      onValueChange={(next) => {
        const order = orders.find((option) => option.value === next);
        if (!order || order.value === value) return;
        measureRows();
        setValue(order.value);
        setAnnouncement(`Sorted: ${order.label}`);
      }}
    />
  );

  const rows = (
    <>
      <ul ref={list} className={styles.rows} aria-label="Tasks">
        {[...source].sort(compareTasks[value]).map((task) => (
          <li key={task.key} className={styles.task}>
            <span className={styles.state}>{renderStatus(task)}</span>
            <div className={styles.summary}>
              <span className={styles.title}>
                <span className={styles.key}>{task.key}</span>
                {task.title}
              </span>
              <span className={styles.byline}>
                {renderAgent ? (
                  <span className={styles.mark}>{renderAgent(task)}</span>
                ) : (
                  <strong>{task.agent}</strong>
                )}
                {task.detail && (
                  <>
                    <span className={styles.dot} aria-hidden="true">
                      ·
                    </span>
                    {task.detail}
                  </>
                )}
              </span>
            </div>
            <span className={styles.age}>{task.age}</span>
          </li>
        ))}
      </ul>
      <span className={styles.announcement} role="status">
        {announcement}
      </span>
    </>
  );

  return phone ? (
    <main className={styles.phone}>
      <h2>Tasks</h2>
      <div>{trigger}</div>
      {rows}
    </main>
  ) : (
    <main className={styles.namedStage}>
      <p className={styles.address} aria-label="Page address">
        lorebay.example.com/rowanfield/research/tasks?sort={value}
      </p>
      <Tray>
        <TrayHeader icon={ListChecks} heading={<h2>Tasks</h2>} />
        <Card size="tight">
          <div className={styles.tools}>
            <span className={styles.mono}>{source.length} tasks</span>
            {trigger}
          </div>
          {rows}
        </Card>
      </Tray>
    </main>
  );
}

export function LongLabelExample() {
  return (
    <main className={styles.stage}>
      <div className={styles.narrow}>
        <SortControl
          options={[
            {
              value: "oldest",
              label:
                "Oldest waiting tasks that need approval from the EU partner team first",
            },
            { value: "newest", label: "Newest first", disabled: true },
          ]}
          value="oldest"
          onValueChange={() => undefined}
        />
      </div>
    </main>
  );
}
