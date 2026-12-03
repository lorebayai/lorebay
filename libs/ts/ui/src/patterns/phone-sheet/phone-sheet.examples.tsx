import {
  ArrowLeftRight,
  BellOff,
  ChevronDown,
  Clock,
  House,
  Inbox,
  Layers,
  Link,
  List,
  MoreHorizontal,
  Pin,
  Search,
  User,
  Wrench,
  X,
} from "lucide-react";
import { useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import {
  PhoneSheet,
  PhoneSheetAction,
  PhoneSheetContent,
  PhoneSheetTrigger,
} from ".";
import styles from "./phone-sheet-stories.module.css";

const tasks = [
  {
    key: "T-41",
    title: "Refunds batch 3",
    state: "Working",
    now: "Matched 18 of 24 orders",
    age: "4 min",
  },
  {
    key: "T-29",
    title: "Crew launch preview",
    state: "Failed",
    now: "Can't open crew-launch-preview.key",
    age: "1 d",
  },
  {
    key: "T-47",
    title: "Interview follow-up emails",
    state: "Working",
    now: "Sent 9 of 14",
    age: "20 min",
  },
  {
    key: "T-48",
    title: "Book story review calls",
    state: "Waiting",
    now: "Which customers go first?",
    age: "3 h",
  },
] as const;
const sections = ["Overview", "Goals", "Tasks", "Knowledge", "Files", "Feed"];
const tabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: List },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: User },
];
const question = "Refund order #4821 in full?";
const detail = [
  "Order #4821 has three items. Two arrived late and one never arrived.",
  "The customer was charged $640.00 on Nov 12 and wrote twice since.",
  "Refunding in full is over the $500 refund cap, so a person has to decide.",
  "A partial refund of $320 covers the two late items and keeps the one that arrived.",
  "It's $640, over the $500 refund cap.",
  "If no answer by 17:00, I'll skip #4821 and list it under Open.",
];

function PhoneFrame({
  anchored,
  children,
}: {
  anchored: boolean;
  children: ReactNode;
}) {
  const active = anchored ? "Spaces" : "Inbox";
  return (
    <div className={styles.frame}>
      <header className={styles.bar}>
        <div className={styles.identity}>
          <span className={styles.tile} data-org={anchored ? undefined : ""}>
            {anchored ? <Icon icon={Wrench} /> : "A"}
          </span>
          <div>
            <div className={styles.organization}>
              {anchored ? "Customer research" : "Rowanfield"}
              <Icon icon={ChevronDown} />
            </div>
            {anchored ? <small>Rowanfield</small> : null}
          </div>
        </div>
        <Icon icon={Search} size="md" />
      </header>
      {anchored ? (
        <div className={styles.sections} aria-hidden="true">
          {sections.map((label) => (
            <span key={label} data-current={label === "Tasks" || undefined}>
              {label}
            </span>
          ))}
        </div>
      ) : null}
      <main className={styles.body}>
        <h1>{anchored ? "Tasks" : "Waiting on you"}</h1>
        {children}
      </main>
      <div className={styles.tabs} aria-hidden="true">
        {tabs.map(({ label, icon }) => (
          <span key={label} data-current={label === active || undefined}>
            <Icon icon={icon} size="md" />
            {label}
            {label === "Inbox" ? <b>3</b> : null}
          </span>
        ))}
      </div>
    </div>
  );
}

type ExampleParts = {
  rowStatus?: (state: (typeof tasks)[number]["state"]) => ReactNode;
  rowAgent?: ReactNode;
  taskContext?: (state: (typeof tasks)[number]["state"]) => ReactNode;
  questionContext?: ReactNode;
  request?: (answerControl: ReactNode, answered: boolean) => ReactNode;
};

function AnchoredExample({
  defaultOpen,
  parts,
}: {
  defaultOpen: boolean;
  parts: ExampleParts;
}) {
  const [task, setTask] = useState<(typeof tasks)[number]>(tasks[0]);
  const [notice, setNotice] = useState("");
  return (
    <PhoneSheet defaultOpen={defaultOpen}>
      <PhoneFrame anchored>
        <div className={styles.rows}>
          {tasks.map((item) => (
            <div key={item.key} className={styles.row}>
              {parts.rowStatus ? (
                <span className={styles.publishedStatus}>
                  {parts.rowStatus(item.state)}
                </span>
              ) : (
                <span className={styles.status} data-state={item.state}>
                  {item.state === "Waiting" ? "Waiting on Miles" : item.state}
                </span>
              )}
              <div className={styles.task}>
                <div>
                  <span className={styles.key}>{item.key}</span> {item.title}
                </div>
                <div className={styles.now}>
                  {parts.rowAgent ?? (
                    <>
                      <span className={styles.mark}>H</span> <b>Harbor</b>
                    </>
                  )}{" "}
                  · {item.now}
                </div>
              </div>
              <span className={styles.age}>{item.age}</span>
              <PhoneSheetTrigger
                render={
                  <IconButton
                    label={`Actions for ${item.key} ${item.title}`}
                    icon={MoreHorizontal}
                    className={styles.rowTrigger}
                    variant="ghost"
                  />
                }
                onClick={() => {
                  setTask(item);
                }}
              />
            </div>
          ))}
        </div>
        <p role="status">{notice}</p>
      </PhoneFrame>
      <PhoneSheetContent
        className={styles.sheet}
        reference={task.key}
        title={task.title}
        context={
          parts.taskContext?.(task.state) ?? `Harbor for Miles · ${task.state}`
        }
      >
        <PhoneSheetAction
          icon={Link}
          onClick={() => {
            setNotice("Copy link: done");
          }}
        >
          Copy link
        </PhoneSheetAction>
        <PhoneSheetAction
          icon={Pin}
          onClick={() => {
            setNotice("Pin to Home: done");
          }}
        >
          Pin to Home
        </PhoneSheetAction>
        <PhoneSheetAction
          icon={BellOff}
          onClick={() => {
            setNotice("Mute this task: done");
          }}
        >
          Mute this task
        </PhoneSheetAction>
        <hr />
        <PhoneSheetAction
          variant="danger"
          icon={X}
          onClick={() => {
            setNotice("Cancel task asks you to confirm next");
          }}
        >
          Cancel task…
        </PhoneSheetAction>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

function QuestionExample({
  tall,
  defaultOpen,
  parts,
}: {
  tall: boolean;
  parts: ExampleParts;
  defaultOpen: boolean;
}) {
  const [answer, setAnswer] = useState("");
  const undo = useRef<HTMLButtonElement>(null);
  const opener = useRef<HTMLButtonElement>(null);
  const answerControl = answer ? (
    <div role="status" className={styles.feedback}>
      You answered “{answer}”.{" "}
      <Button
        size="sm"
        variant="ghost"
        ref={undo}
        onClick={() => {
          setAnswer("");
          requestAnimationFrame(() => opener.current?.focus());
        }}
      >
        Undo
      </Button>
    </div>
  ) : (
    <PhoneSheetTrigger
      render={
        <Button variant="primary" ref={opener} className={styles.openAnswer} />
      }
    >
      Answer
    </PhoneSheetTrigger>
  );
  return (
    <PhoneSheet
      defaultOpen={defaultOpen}
      onOpenChangeComplete={(open) => {
        if (!open) undo.current?.focus();
      }}
    >
      <PhoneFrame anchored={false}>
        {parts.request?.(answerControl, Boolean(answer)) ?? (
          <div className={styles.request}>
            <span className={styles.tile}>H</span>
            <div>
              <div className={styles.requestContext}>
                <strong>Harbor</strong> asks you · Customer research
              </div>
              <div>{question}</div>
            </div>
            <span className={styles.amount}>$640</span>
          </div>
        )}
        {parts.request ? null : answerControl}
      </PhoneFrame>
      <PhoneSheetContent
        className={styles.sheet}
        variant="question"
        size={tall ? "tall" : "resting"}
        title={question}
        context={
          parts.questionContext ?? "Harbor · Customer research · $640 · 1 d"
        }
        detail={
          tall
            ? [...detail, ...detail].map((paragraph, index) => (
                <p key={`${String(index)}-${paragraph}`}>{paragraph}</p>
              ))
            : undefined
        }
        finalFocus={() => undo.current ?? opener.current}
      >
        <PhoneSheetAction
          variant="primary"
          onClick={() => {
            setAnswer("Refund $640");
          }}
        >
          Refund $640
        </PhoneSheetAction>
        <PhoneSheetAction
          variant="secondary"
          onClick={() => {
            setAnswer("Refund $320");
          }}
        >
          Refund $320
        </PhoneSheetAction>
        <PhoneSheetAction variant="secondary">
          Write my own answer
        </PhoneSheetAction>
        <hr />
        <div className={styles.quietActions}>
          <PhoneSheetAction icon={ArrowLeftRight}>Hand off…</PhoneSheetAction>
          <PhoneSheetAction icon={Clock}>Answer later…</PhoneSheetAction>
        </div>
      </PhoneSheetContent>
    </PhoneSheet>
  );
}

export function PhoneSheetExample({
  variant = "anchored",
  defaultOpen = true,
  tall = false,
  parts = {},
}: {
  variant?: "anchored" | "question";
  defaultOpen?: boolean;
  tall?: boolean;
  parts?: ExampleParts;
}) {
  return variant === "anchored" ? (
    <AnchoredExample defaultOpen={defaultOpen} parts={parts} />
  ) : (
    <QuestionExample defaultOpen={defaultOpen} tall={tall} parts={parts} />
  );
}
