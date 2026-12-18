import {
  BellOff,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  Copy,
  Ellipsis,
  Home,
  Inbox,
  Layers,
  Link as LinkIcon,
  Newspaper,
  Pin,
  Search,
  User,
  Wrench,
  X,
} from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Badge } from "../../primitives/badge";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Delayed } from "../../primitives/delayed";
import { IconButton } from "../../primitives/icon-button";
import { Link } from "../../primitives/link";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../primitives/menu";
import { Skeleton } from "../../primitives/skeleton";
import { StateChip, type StateChipTone } from "../../primitives/state-chip";
import { Tile } from "../../primitives/tile";
import { InlineOverflow } from "../../styles/inline-overflow";
import { PageHeader } from "../page-header";
import { SidePanel } from "./side-panel";
import styles from "./side-panel.stories.module.css";

type Task = {
  key: string;
  title: string;
  agent: string;
  state:
    | "Working"
    | "Failed"
    | "Quiet"
    | "Waiting"
    | "Planned"
    | "Done"
    | "Returned";
  now: string;
  age: string;
  code: string;
  url?: string;
  spaceLabel?: string;
  spacePath?: string;
  organization?: string;
  sponsor?: string;
  request?: { title: string; href: string };
  waitingOn?: string;
  started?: string;
  visibleTo?: string;
};

const tasks: [Task, ...Task[]] = [
  {
    key: "T-41",
    title: "Refunds batch 3",
    agent: "Harbor",
    state: "Working",
    now: "Matched 18 of 24 orders",
    age: "4 min",
    code: "9kd3mx2q",
  },
  {
    key: "T-29",
    title: "Crew launch preview",
    agent: "Harbor",
    state: "Failed",
    now: "Can't open crew-launch-preview.key",
    age: "1 d",
    code: "2wp8cn5v",
  },
  {
    key: "T-46",
    title: "Support macros",
    agent: "Tide",
    state: "Quiet",
    now: "Quiet for 6 h",
    age: "6 h",
    code: "7bq3ld8y",
  },
  {
    key: "T-47",
    title: "Interview follow-up emails",
    agent: "Harbor",
    state: "Working",
    now: "Sent 9 of 14",
    age: "20 min",
    code: "6jt4rb9h",
  },
  {
    key: "T-48",
    title: "Book story review calls",
    agent: "Harbor",
    state: "Waiting",
    now: "Waiting on Miles: which customers go first?",
    age: "3 h",
    code: "8mf2ks7d",
  },
  {
    key: "T-49",
    title: "Refunds batch 4",
    agent: "Harbor",
    state: "Planned",
    now: "Starts after T-41",
    age: "",
    code: "3xv6np4g",
  },
  {
    key: "T-50",
    title: "Partner FAQ",
    agent: "Tide",
    state: "Done",
    now: "Answered 12 questions",
    age: "1 d",
    code: "4kr8tm6e",
  },
  {
    key: "T-51",
    title: "Refund email macros",
    agent: "Harbor",
    state: "Returned",
    now: "Miles returned v1: check answer 9 against the cap",
    age: "5 h",
    code: "5cz9hw2t",
  },
];

type ExampleParts = {
  rowAgent?: (agent: string) => ReactNode;
  harness?: (agent: string) => ReactNode;
  status?: (task: Task, inList: boolean) => ReactNode;
  goals?: ReactNode;
};

const tones: Record<string, StateChipTone> = {
  Working: "info",
  Failed: "off",
  Quiet: "neutral",
  Waiting: "risk",
  Planned: "neutral",
  Done: "on",
  Returned: "risk",
};

function Mark({ agent, className }: { agent: string; className?: string }) {
  return (
    <Tile
      className={className}
      letter={agent[0] ?? ""}
      size="sm"
      tone={agent === "Harbor" ? "tint-3" : "tint-1"}
    />
  );
}

function Status({
  task,
  parts,
  inList = false,
}: {
  task: Task;
  parts: ExampleParts;
  inList?: boolean;
}) {
  const waiting = task.state === "Waiting";
  return (
    parts.status?.(task, inList) ?? (
      <StateChip
        tone={waiting ? "neutral" : tones[task.state]}
        leading={
          waiting ? (
            <Avatar size="xs" variant="pale" aria-hidden="true">
              <AvatarFallback>L</AvatarFallback>
            </Avatar>
          ) : undefined
        }
      >
        {waiting
          ? "Waiting on Miles"
          : task.state === "Quiet" && inList
            ? `Quiet for ${task.age}`
            : task.state}
      </StateChip>
    )
  );
}

function PhoneTabs() {
  const tabs = [
    ["Home", Home],
    ["Inbox", Inbox],
    ["Feed", Newspaper],
    ["Spaces", Layers],
    ["Me", User],
  ] as const;
  return (
    <div className={styles.tabs} aria-hidden="true">
      {tabs.map(([label, icon]) => (
        <span key={label} data-current={label === "Spaces" ? "" : undefined}>
          <Icon icon={icon} />
          {label}
          {label === "Inbox" && <Badge className={styles.inboxCount}>3</Badge>}
        </span>
      ))}
    </div>
  );
}

function Breadcrumb({ parts }: { parts: string[] }) {
  return (
    <nav className={styles.breadcrumb} aria-label="Breadcrumb">
      {parts.map((part, index) => (
        <span
          key={part}
          aria-current={index === parts.length - 1 ? "page" : undefined}
        >
          {index > 0 && <Icon icon={ChevronRight} />}
          {part}
        </span>
      ))}
    </nav>
  );
}

function Loading() {
  return (
    <div role="status" aria-label="Loading the task" className={styles.loading}>
      <Delayed delayMs={400} className={styles.skeleton}>
        <Skeleton />
        <Skeleton />
        <Skeleton />
        <Skeleton />
        <Skeleton />
        <Skeleton />
      </Delayed>
    </div>
  );
}

function recordUrl(task: Task) {
  return task.url ?? `lorebay.example.com/t/${task.code}`;
}

function CopyPrompt({
  task,
  copy,
  className,
}: {
  task: Task;
  copy: (value: string, label: string) => void;
  className?: string;
}) {
  const prompt = `Connect to the Lorebay server "Lorebay · ${task.organization ?? "Rowanfield"}".\nWork on ${task.key} ${task.title} in ${task.spaceLabel ?? "Ops"} as ${task.agent}.\nAsk me before you take any action.`;
  return (
    <Button
      className={className}
      leadingIcon={Copy}
      onClick={() => {
        copy(prompt, "Prompt copied");
      }}
    >
      Copy a prompt for {task.agent}
    </Button>
  );
}

function Detail({
  task,
  parts,
  worst,
  full,
  promptInFooter,
  copy,
}: {
  task: Task;
  parts: ExampleParts;
  worst: boolean;
  full?: boolean;
  promptInFooter?: boolean;
  copy: (value: string, label: string) => void;
}) {
  const title =
    worst && !task.spaceLabel
      ? "Reconcile October refunds for Tidewater Print and three partner accounts in the EU"
      : task.title;
  const facts: [string, ReactNode][] = [
    ["For", task.sponsor ?? "Elena"],
    ["Started", task.started ?? "Nov 20"],
  ];
  if (task.request || (!task.spaceLabel && task.key === "T-41")) {
    facts.push([
      "Asks you",
      <Link href={task.request?.href ?? "#refund-order"}>
        {task.request?.title ?? "Refund order #4821 in full? · $640"}
      </Link>,
    ]);
  }
  if (task.state === "Waiting" && (task.waitingOn || !task.spaceLabel)) {
    facts.push([
      "Waiting on",
      task.waitingOn ?? "Miles Carter · Which customers go first?",
    ]);
  }
  facts.push([
    "Short link",
    <span className={styles.shortLink}>
      <InlineOverflow as="span" className={styles.shortAddress}>
        {recordUrl(task)}
      </InlineOverflow>
      <IconButton
        size="sm"
        icon={Copy}
        label="Copy short link"
        onClick={() => {
          copy(recordUrl(task), "Short link copied");
        }}
      />
    </span>,
  ]);
  if (worst && task.spaceLabel) {
    facts.push(
      ["Space", task.spaceLabel],
      [
        "Agent",
        <>
          {task.agent} {parts.harness?.(task.agent)}
        </>,
      ],
    );
    if (task.visibleTo) facts.push(["Seen by", task.visibleTo]);
  } else if (worst) {
    facts.push(
      ["Goal", "Q4 customer stories"],
      ["Space", task.spaceLabel ?? "Customer research"],
      [
        "Agent",
        <>
          {task.agent} {parts.harness?.(task.agent)}
        </>,
      ],
      ["Checks", "3 of 4 passed"],
      ["Goal budget", "$63 of $150"],
      ["Linked entries", "Refund policy, Returns window, Escalations"],
      ["Created by", "Elena, from a prompt in Claude Code"],
      ["Seen by", "Everyone in Customer research"],
    );
  }
  return (
    <>
      <PageHeader
        className={full ? undefined : styles.detailHeader}
        title={title}
        recordKey={task.key}
        status={<Status task={task} parts={parts} />}
        metadataLeading={<Mark agent={task.agent} />}
        metadata={
          <>
            {task.agent} {parts.harness?.(task.agent)} for{" "}
            {task.sponsor ?? "Elena"} · {task.spaceLabel ?? "Customer research"}
            {task.age && ` · ${task.age}`}
          </>
        }
        actions={
          full && (
            <Button
              leadingIcon={LinkIcon}
              onClick={() => {
                copy(recordUrl(task), "Link copied");
              }}
            >
              Copy link
            </Button>
          )
        }
      />
      <p className={styles.now}>{task.now}</p>
      <dl className={styles.facts}>
        {facts.map(([label, value]) => (
          <div key={label}>
            <dt>{label}</dt>
            <InlineOverflow as="dd" className={styles.factValue}>
              {value}
            </InlineOverflow>
          </div>
        ))}
      </dl>
      {!promptInFooter && (
        <CopyPrompt task={task} copy={copy} className={styles.prompt} />
      )}
    </>
  );
}

function TaskRows({
  items,
  selected,
  parts,
  onSelect,
}: {
  items: Task[];
  selected?: Task;
  parts: ExampleParts;
  onSelect: (task: Task, element: HTMLButtonElement) => void;
}) {
  return (
    <div className={styles.rows}>
      {items.map((task) => (
        <button
          key={task.key}
          type="button"
          className={styles.row}
          data-task={task.key}
          aria-current={selected?.key === task.key ? "true" : undefined}
          onClick={(event) => {
            onSelect(task, event.currentTarget);
          }}
        >
          <span className={styles.rowStatus}>
            <Status task={task} parts={parts} inList />
          </span>
          <span className={styles.rowMain}>
            <span className={styles.rowTitle}>
              <span>{task.key}</span>
              {task.title}
            </span>
            <span className={styles.rowNow}>
              {parts.rowAgent?.(task.agent) ?? (
                <>
                  <Mark agent={task.agent} className={styles.rowMark} />{" "}
                  <b>{task.agent}</b>
                </>
              )}
              {(!parts.rowAgent || task.state !== "Quiet") && (
                <span className={styles.rowDot} aria-hidden="true">
                  {" · "}
                </span>
              )}
              {task.state === "Waiting" && !task.spaceLabel
                ? "Which customers go first?"
                : task.state === "Quiet"
                  ? ""
                  : task.now}
            </span>
          </span>
          <span className={styles.rowAge}>{task.age}</span>
        </button>
      ))}
    </div>
  );
}

export function PanelExample({
  variant = "push",
  source = tasks,
  initial = "demo",
  parts = {},
  footer = false,
  keepList = false,
  recordTools = false,
  customHeader = false,
}: {
  source?: readonly [Task, ...Task[]];
  variant?: "push" | "overlay" | "record";
  initial?: "demo" | "worst" | "loading" | "back" | "expanded";
  parts?: ExampleParts;
  footer?: boolean;
  keepList?: boolean;
  recordTools?: boolean;
  customHeader?: boolean;
}) {
  const overlay = variant !== "push" && !keepList;
  const [task, setTask] = useState(source[0]);
  const [open, setOpen] = useState(
    initial !== "back" && initial !== "expanded",
  );
  const [expanded, setExpanded] = useState(initial === "expanded");
  const [filtered, setFiltered] = useState(true);
  const [announcement, setAnnouncement] = useState("");
  const opener = useRef<HTMLElement>(null);
  const listFallback = useRef<HTMLDivElement>(null);
  const fullBack = useRef<HTMLButtonElement>(null);
  const focusFull = useRef(false);
  const focusList = useRef(false);
  const filterAgent = source[0].agent;
  const listSpace = source[0].spaceLabel;
  const listTasks = source.filter(
    (item) => !filtered || item.agent === filterAgent,
  );
  const homeTasks = source.filter(
    (item) => item.agent === filterAgent && item.state === "Working",
  );
  const label = `Task ${task.key}`;
  const location = `${task.spacePath ?? "lorebay.example.com/rowanfield/research/tasks"}${open || expanded ? `/${task.key}` : filtered ? (task.spacePath ? "?view=list" : "?view=list&goal=G-2") : ""}`;

  useEffect(() => {
    opener.current =
      listFallback.current?.querySelector(
        `[data-task="${CSS.escape(source[0].key)}"]`,
      ) ?? null;
  }, [source]);

  useEffect(() => {
    if (expanded && focusFull.current) {
      focusFull.current = false;
      fullBack.current?.focus();
    }
    if (!expanded && focusList.current) {
      focusList.current = false;
      const target = opener.current?.isConnected
        ? opener.current
        : listFallback.current;
      target?.focus({ preventScroll: true });
    }
  }, [expanded]);

  const copy = (value: string, message: string) => {
    void navigator.clipboard.writeText(value).then(
      () => {
        setAnnouncement(message);
      },
      () => {
        setAnnouncement("Couldn't access the clipboard");
      },
    );
  };
  const panelFooter = footer ? (
    <CopyPrompt task={task} copy={copy} />
  ) : undefined;
  const select = (next: Task, row: HTMLButtonElement) => {
    opener.current = row;
    setTask(next);
    setOpen(true);
    setAnnouncement(`${next.key} opened`);
  };
  const setPanelOpen = (next: boolean) => {
    setOpen(next);
    if (!next) setAnnouncement("Panel closed");
  };
  const expand = () => {
    focusFull.current = true;
    setOpen(false);
    setExpanded(true);
  };
  const back = () => {
    focusList.current = true;
    setExpanded(false);
  };
  const list = (
    <div className={styles.list} ref={listFallback} tabIndex={-1}>
      <div className={styles.phoneListBar} aria-hidden="true">
        <Tile icon={Wrench} size="phone" />
        <span>
          <b>
            {listSpace ?? "Ops"} <Icon icon={ChevronDown} />
          </b>
          <small>{source[0].organization ?? "Rowanfield"}</small>
        </span>
        <Icon icon={Search} />
      </div>
      <div className={styles.phoneSections} aria-hidden="true">
        <span>Overview</span>
        <span>Goals</span>
        <span data-current="">Tasks</span>
        <span>Knowledge</span>
        <span>Files</span>
        <span>Feed</span>
      </div>
      <div className={styles.listBody}>
        <h1>Tasks</h1>
        {filtered && (
          <div className={styles.filter}>
            Agent: {filterAgent}
            <IconButton
              icon={X}
              label={`Remove the filter Agent: ${filterAgent}`}
              size="sm"
              onClick={() => {
                setFiltered(false);
                listFallback.current?.focus({ preventScroll: true });
                setAnnouncement("Filter removed");
              }}
            />
          </div>
        )}
        <TaskRows
          items={listTasks}
          selected={open ? task : undefined}
          parts={parts}
          onSelect={select}
        />
      </div>
      <div className={styles.phoneListFooter}>
        <PhoneTabs />
      </div>
    </div>
  );
  const phoneActions = (
    <Menu
      presentation="popover"
      onAction={(value) => {
        if (value === "copy") copy(recordUrl(task), "Link copied");
        else setAnnouncement(value === "pin" ? "Pinned to Home" : "Task muted");
      }}
    >
      <MenuTrigger
        render={<IconButton icon={Ellipsis} label="More actions" />}
      />
      <MenuContent align="end">
        <MenuItem value="copy">
          <Icon icon={LinkIcon} />
          Copy link
        </MenuItem>
        <MenuItem value="pin">
          <Icon icon={Pin} />
          Pin to Home
        </MenuItem>
        <MenuItem value="mute">
          <Icon icon={BellOff} />
          Mute this task
        </MenuItem>
      </MenuContent>
    </Menu>
  );

  return (
    <main className={styles.stage}>
      {!overlay && (
        <p className={styles.address} aria-label="Page address">
          <InlineOverflow as="span" className={styles.addressText}>
            {location}
          </InlineOverflow>
        </p>
      )}
      <Card className={styles.card}>
        <div hidden={expanded}>
          <div className={styles.desktopCrumb}>
            <Breadcrumb
              parts={
                overlay ? ["Home"] : [listSpace ?? "Customer research", "Tasks"]
              }
            />
          </div>
          {overlay && (
            <div className={styles.home} ref={listFallback} tabIndex={-1}>
              <h1>Home</h1>
              <p>Goals</p>
              {parts.goals ?? (
                <ul>
                  <li>Q4 customer stories</li>
                  <li>Crew launch</li>
                  <li>Customer interview round</li>
                </ul>
              )}
              <p>Working now</p>
              <TaskRows items={homeTasks} parts={parts} onSelect={select} />
            </div>
          )}
          {!overlay && (
            <SidePanel
              className={styles.push}
              variant={variant === "record" ? "record" : "push"}
              open={open}
              onOpenChange={setPanelOpen}
              contentKey={task.key}
              label={label}
              list={list}
              onExpand={expand}
              returnFocus={opener}
              phoneBackLabel="Tasks"
              phoneActions={phoneActions}
              recordHeader={
                customHeader
                  ? { title: task.title, actions: phoneActions }
                  : undefined
              }
              phoneFooter={<PhoneTabs />}
              footer={panelFooter}
            >
              {initial === "loading" ? (
                <Loading />
              ) : (
                <Detail
                  task={task}
                  parts={parts}
                  worst={initial === "worst"}
                  promptInFooter={footer}
                  copy={copy}
                />
              )}
            </SidePanel>
          )}
        </div>
        {expanded && (
          <>
            <Breadcrumb
              parts={[
                task.spaceLabel ?? "Customer research",
                "Tasks",
                task.key,
              ]}
            />
            <div className={styles.full}>
              <Button
                ref={fullBack}
                className={styles.fullBack}
                variant="ghost"
                size="sm"
                leadingIcon={ChevronLeft}
                onClick={back}
              >
                Back to {overlay ? "Home" : "the list"}
              </Button>
              <Detail
                task={task}
                parts={parts}
                worst={initial === "worst"}
                full
                copy={copy}
              />
            </div>
          </>
        )}
      </Card>
      {overlay && (
        <SidePanel
          {...(variant === "record"
            ? {
                variant: "record",
                description: "Records for Nursery rollout",
                phoneActions: recordTools ? phoneActions : undefined,
                recordHeader: customHeader
                  ? { title: task.title, actions: phoneActions }
                  : undefined,
              }
            : { variant: "overlay" })}
          label={label}
          open={open}
          onOpenChange={setPanelOpen}
          onExpand={expand}
          returnFocus={opener}
          footer={panelFooter}
        >
          <Detail
            task={task}
            parts={parts}
            worst={false}
            promptInFooter={footer}
            copy={copy}
          />
        </SidePanel>
      )}
      <div className={styles.announcement} role="status">
        {announcement}
      </div>
    </main>
  );
}

export function PinnedExample() {
  const [task, setTask] = useState(tasks[0]);
  const [open, setOpen] = useState(true);
  return (
    <main className={styles.pinned}>
      <SidePanel
        pinned
        open={open}
        onOpenChange={setOpen}
        contentKey={task.key}
        label={`Task ${task.key}`}
        onExpand={() => {
          setOpen(false);
        }}
        list={
          <>
            <h1>Tasks</h1>
            <TaskRows
              items={tasks}
              selected={open ? task : undefined}
              parts={{}}
              onSelect={(next) => {
                setTask(next);
                setOpen(true);
              }}
            />
          </>
        }
      >
        <Detail task={task} parts={{}} worst={false} copy={() => undefined} />
      </SidePanel>
    </main>
  );
}
