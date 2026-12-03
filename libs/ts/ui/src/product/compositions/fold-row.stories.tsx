import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileText, Inbox, ListChecks } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import { Icon } from "../../icon";
import { FoldRow } from "../../patterns/fold-row";
import { SidePanel } from "../../patterns/side-panel";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { cx } from "../../styles/cx";
import { AnswerCard } from "../requests/answer-card";
import { reviewFrame } from "../requests/answer-card/answer-card.fixtures";
import type { AnswerPick } from "../requests/answer-options";
import { RequestRowHeld } from "../requests/request-row";
import { AgentMark } from "../shared/agent-mark";
import { StatusLabel, type StatusState } from "../shared/status-label";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { world } from "../story-data/world";
import {
  TaskStrip,
  TaskStripList,
  type TaskStripTask,
} from "../tasks/task-strip";
import styles from "./fold-row-stories.module.css";

const meta = {
  title: "Product/Compositions/FoldRow",
  component: FoldRow,
  parameters: { layout: "padded", controls: { disable: true } },
} satisfies Meta<typeof FoldRow>;

export default meta;
type Story = StoryObj;

const files = ["orders-nov.csv", "store-export.csv", "cap-exceptions.md"];
const resultTitles = [
  "SPRING10 merged into the student rule",
  "WELCOME5 merged into the new-customer rule",
  "SUMMER15 retired",
  "FRIEND20 kept as it is",
  "Rule order fixed on 3 plans",
];
const harborName =
  world.agents.find(({ id }) => id === "harbor")?.name ?? "Harbor";
const harborTasks: TaskStripTask[] = world.tasks
  .filter(({ key }) => ["T-41", "T-47", "T-48", "T-29"].includes(key))
  .map(({ key, state, title, now }) => ({
    taskKey: key,
    title,
    state: state.toLowerCase() as StatusState<"task">,
    now: state === "Working" ? now : undefined,
    who: key === "T-48" ? "Miles Carter" : undefined,
  }))
  .sort((a, b) => Number(a.state === "failed") - Number(b.state === "failed"));
const harborRequests = [
  ...world.requests
    .filter(({ id }) => id === "r2")
    .map((request) => ({
      ...request,
      who: world.me.name,
    })),
  ...world.waitingOnOthers.filter(({ id }) => id === "o1" || id === "o3"),
];
const orders = Array.from({ length: 18 }, (_, index) => ({
  id: 4800 + index,
  total: `$${(120 + index * 17).toFixed(2)}`,
}));

function Specimen({
  caption,
  children,
}: {
  caption: string;
  children: ReactNode;
}) {
  return (
    <figure className={styles.specimen}>
      <figcaption>{caption}</figcaption>
      {children}
    </figure>
  );
}

function FileList({ names = files }: { names?: string[] }) {
  return (
    <ul role="list" className={styles.items}>
      {names.map((name) => (
        <li key={name}>
          <span className={styles.file}>
            <Icon icon={FileText} className={styles.fileIcon} />
            <span>{name}</span>
          </span>
        </li>
      ))}
    </ul>
  );
}

function InlineExamples() {
  const [revision, setRevision] = useState(0);

  return (
    <main>
      <Button
        variant="ghost"
        size="sm"
        className={styles.reset}
        onClick={() => {
          setRevision((previous) => previous + 1);
        }}
      >
        Reset demo
      </Button>
      <div className={cx(styles.stage, styles.grid)} key={revision}>
        {[
          { caption: "Folded", label: "3 supporting files" },
          { caption: "Open", label: "3 supporting files", open: true },
          {
            caption: "One item",
            label: "1 supporting file",
            names: files.slice(0, 1),
          },
          {
            caption: "None: nothing to open",
            label: "0 supporting files",
            disabled: true,
          },
          {
            caption: "Worst case",
            label:
              "99+ supporting files for Überweisung an Müller GmbH, Rechnungsprüfung für November",
            names: [
              "Überweisung-an-Müller-GmbH-$1,240,000.00-請求書の確認.csv",
            ],
            open: true,
          },
        ].map(({ caption, label, open, names, disabled }) => (
          <Specimen key={caption} caption={caption}>
            <Tray>
              <Card size="tight">
                <FoldRow label={label} defaultOpen={open} disabled={disabled}>
                  {!disabled && <FileList names={names} />}
                </FoldRow>
                {disabled && (
                  <p className={styles.empty}>No supporting files yet.</p>
                )}
              </Card>
            </Tray>
          </Specimen>
        ))}
      </div>
    </main>
  );
}

function HarborWork() {
  return (
    <Specimen caption="Open with a live child: Harbor's open work">
      <Tray>
        <TrayHeader icon={ListChecks} heading={<h2>Agents</h2>} />
        <Card size="tight">
          <FoldRow
            variant="header"
            label={<strong>{harborName}</strong>}
            count="7 open"
            leading={<Tile letter="H" tone="tint-3" size="sm" aria-hidden />}
            action={
              <Button
                size="sm"
                variant="ghost"
                render={<a href="/agents/harbor" />}
              >
                Open Harbor
              </Button>
            }
            defaultOpen
          >
            <div className={styles.harborWork}>
              <TaskStripList aria-label="Harbor’s open tasks">
                {harborTasks.map((task) => (
                  <TaskStrip key={task.taskKey} task={task} />
                ))}
              </TaskStripList>
              <ul
                className={cx(styles.items, styles.harborRequests)}
                role="list"
              >
                {harborRequests.map(({ id, q, who }) => (
                  <li key={id}>
                    <span className={styles.itemTitle}>{q}</span>
                    <StatusLabel
                      object="request"
                      state="waiting"
                      viewer={world.me.name}
                      who={who}
                    />
                  </li>
                ))}
              </ul>
            </div>
          </FoldRow>
        </Card>
      </Tray>
    </Specimen>
  );
}

function LongName() {
  return (
    <Specimen caption="Worst case: long name, many open">
      <Tray>
        <Card size="tight">
          <FoldRow
            variant="header"
            label={<strong>Reconciliation helper for EMEA</strong>}
            count="99+ open"
            leading={<Tile letter="H" tone="tint-3" size="sm" aria-hidden />}
            action={
              <Button
                size="sm"
                variant="ghost"
                aria-label="Open Reconciliation helper for EMEA"
                render={<a href="/agents/reconciliation-helper" />}
              >
                Open
              </Button>
            }
          >
            <ul className={styles.items} role="list">
              <li>
                <span className={styles.itemTitle}>
                  Überweisung an Müller GmbH
                </span>
                <StatusLabel object="task" state="working" />
              </li>
            </ul>
          </FoldRow>
        </Card>
      </Tray>
    </Specimen>
  );
}

const holdMilliseconds = 10_000;
type Held = { pick: AnswerPick; expires: number };
type Recorded = { pick: AnswerPick; time: string };
type Choice =
  { kind: "held"; held: Held } | { kind: "recorded"; recorded: Recorded };

function record(held: Held): Choice {
  return {
    kind: "recorded",
    recorded: {
      pick: held.pick,
      time: "10:24",
    },
  };
}

function HeldDecision({
  held,
  onUndo,
  undoRef,
}: {
  held: Held;
  onUndo: () => void;
  undoRef: Ref<HTMLButtonElement>;
}) {
  const { option, text } = held.pick;
  return (
    <RequestRowHeld
      className={styles.held}
      variant="line"
      verb={option.outcome?.verb ?? "Answered"}
      detail={`${option.outcome?.subject ?? option.label}${text ? ` · “${text}”` : ""}`}
      until={held.expires}
      undoRef={undoRef}
      onUndo={onUndo}
    />
  );
}

function ReviewPreview() {
  return (
    <figure className={styles.resultPreview}>
      <figcaption>5 results</figcaption>
      <ol role="list">
        {resultTitles.map((title, index) => (
          <li key={title}>
            <span aria-hidden>{index + 1}</span>
            <span>{title}</span>
          </li>
        ))}
      </ol>
    </figure>
  );
}

function ReviewExample({ phone }: { phone: boolean }) {
  const [open, setOpen] = useState(false);
  const [choice, setChoice] = useState<Choice>();
  const [announcement, setAnnouncement] = useState("");
  const opener = useRef<HTMLButtonElement>(null);
  const disclosure = useRef<HTMLButtonElement>(null);
  const returnFocus = useRef<HTMLElement>(null);
  const pushedPage = useRef<HTMLDivElement>(null);
  const listScroll = useRef(0);
  const card = useRef<HTMLElement>(null);
  const undoButton = useRef<HTMLButtonElement>(null);
  const focusNext = useRef<
    "undo" | "result" | "disclosure" | { option: string }
  >(undefined);
  const wasOpen = useRef(false);

  const held = choice?.kind === "held" ? choice.held : undefined;
  const recorded = choice?.kind === "recorded" ? choice.recorded : undefined;
  const result = recorded?.pick.option.outcome?.status;
  const state = result?.object === "review" ? result.state : "to-review";
  const words =
    state === "accepted"
      ? "5 results · accepted"
      : state === "returned"
        ? "5 results · sent back"
        : "5 results";
  const options = reviewFrame.answerOptions?.options ?? [];

  useEffect(() => {
    if (!held) return;
    const timer = window.setTimeout(
      () => {
        if (opener.current?.matches(":focus")) {
          focusNext.current = "disclosure";
        } else if (undoButton.current?.matches(":focus")) {
          focusNext.current = "result";
        }
        setChoice((current) =>
          current?.kind === "held" && current.held === held
            ? record(held)
            : current,
        );
        setAnnouncement("");
      },
      Math.max(0, held.expires - Date.now()),
    );
    return () => {
      window.clearTimeout(timer);
    };
  }, [held]);

  useLayoutEffect(() => {
    returnFocus.current = recorded ? disclosure.current : opener.current;
    const focus = focusNext.current;
    focusNext.current = undefined;
    if (focus === "disclosure") {
      const trigger = disclosure.current;
      if (
        trigger &&
        trigger.ownerDocument.activeElement === trigger.ownerDocument.body
      ) {
        trigger.focus({ preventScroll: true });
      }
    } else if (open && focus) {
      const target =
        focus === "undo"
          ? undoButton.current
          : typeof focus === "string"
            ? card.current?.querySelector<HTMLElement>(`[data-answer-${focus}]`)
            : Array.from(
                card.current?.querySelectorAll<HTMLElement>(
                  "[data-answer-option]",
                ) ?? [],
              ).find(
                (control) => control.dataset.answerOption === focus.option,
              );
      target?.focus({ preventScroll: true });
    }
    if (phone && wasOpen.current !== open) {
      const target = open
        ? pushedPage.current?.querySelector("button")
        : (opener.current ?? disclosure.current);
      window.scrollTo({
        top: open ? 0 : listScroll.current,
        behavior: "instant",
      });
      target?.focus({ preventScroll: true });
    }
    wasOpen.current = open;
  }, [choice, open, phone, recorded]);

  function choose(pick: AnswerPick) {
    focusNext.current = "undo";
    setAnnouncement(
      `${pick.option.outcome?.verb ?? "Answered"} ${pick.option.outcome?.subject ?? ""}. Undo for 10 seconds.`,
    );
    setChoice({
      kind: "held",
      held: { pick, expires: Date.now() + holdMilliseconds },
    });
  }

  function undo() {
    if (!held) return;
    if (held.expires <= Date.now()) {
      focusNext.current = "result";
      setChoice(record(held));
      setAnnouncement("");
      return;
    }
    focusNext.current = { option: held.pick.option.id };
    setChoice(undefined);
    setAnnouncement("Undone");
  }

  function openReview() {
    if (phone) listScroll.current = window.scrollY;
    setOpen(true);
  }

  const action = recorded ? (
    <StatusLabel object="review" state={state} />
  ) : (
    <Button
      variant="secondary"
      size="sm"
      ref={opener}
      aria-haspopup={phone ? undefined : "dialog"}
      aria-expanded={phone ? undefined : open}
      onClick={openReview}
    >
      Open
    </Button>
  );
  const fold = (
    <FoldRow
      variant="header"
      label={words}
      action={action}
      defaultOpen={phone}
      triggerRef={disclosure}
    >
      <ul
        className={styles.items}
        role="list"
        data-settled={recorded ? "" : undefined}
      >
        {resultTitles.map((title) => (
          <li key={title}>
            <span className={styles.itemTitle}>{title}</span>
            <StatusLabel object="review" state={state} />
          </li>
        ))}
      </ul>
    </FoldRow>
  );
  const answer = (
    <AnswerCard
      key={recorded ? "recorded" : "unrecorded"}
      ref={card}
      className={cx(styles.reviewCard, phone && styles.phoneReview)}
      onFocusCapture={(event) => {
        if (event.target instanceof HTMLElement) {
          event.target.scrollIntoView({
            block: "nearest",
            inline: "nearest",
            behavior: "instant",
          });
        }
      }}
      request={reviewFrame.request}
      reviewDetail={<ReviewPreview />}
      decision={
        held ? (
          <HeldDecision held={held} onUndo={undo} undoRef={undoButton} />
        ) : undefined
      }
      answerOptions={{
        options,
        onPick: choose,
        initialState: recorded ? { kind: "recorded", ...recorded } : undefined,
      }}
    />
  );
  const status = (
    <VisuallyHidden role="status">
      {open ? announcement : recorded ? words : ""}
    </VisuallyHidden>
  );

  if (phone) {
    return (
      <>
        <div className={styles.phoneStack}>
          <div inert={open}>
            <PhoneStoryShell
              space="crew"
              section="Tasks"
              tab="Spaces"
              inbox={3}
              covered={open}
            >
              <div className={styles.phoneFolds}>
                {fold}
                <FoldRow label="3 supporting files">
                  <FileList />
                </FoldRow>
              </div>
            </PhoneStoryShell>
          </div>
          {open && (
            <div ref={pushedPage}>
              <PhoneStoryShell
                space="crew"
                tab="Spaces"
                inbox={3}
                push={{
                  back: "Tasks",
                  title: "Review",
                  onBack: () => {
                    setOpen(false);
                  },
                }}
              >
                {answer}
              </PhoneStoryShell>
            </div>
          )}
        </div>
        {status}
      </>
    );
  }

  return (
    <main className={cx(styles.stage, styles.grid)}>
      <Specimen caption="A request fold: Quill's review results">
        <Tray>
          <TrayHeader icon={Inbox} heading={<h2>Waiting on you</h2>} />
          <Card size="tight">
            <div className={styles.asker}>
              <AgentMark name={reviewFrame.request.asker.name} tone="tint-1" />
              <span>{reviewFrame.request.question}</span>
            </div>
            {fold}
          </Card>
        </Tray>
      </Specimen>
      <HarborWork />
      <LongName />
      <SidePanel
        variant="overlay"
        label="Review from Quill"
        open={open}
        onOpenChange={setOpen}
        returnFocus={returnFocus}
      >
        {answer}
        {status}
      </SidePanel>
      {!open && status}
    </main>
  );
}

function ReviewStory({ phone = false }: { phone?: boolean }) {
  const [revision, setRevision] = useState(0);

  return (
    <div className={phone ? styles.phoneExample : undefined}>
      <ReviewExample key={revision} phone={phone} />
      <Button
        variant="ghost"
        size="sm"
        className={styles.reset}
        onClick={() => {
          setRevision((previous) => previous + 1);
        }}
      >
        Reset demo
      </Button>
    </div>
  );
}

export const Inline: Story = { render: () => <InlineExamples /> };
export const CountedHeader: Story = { render: () => <ReviewStory /> };
export const Panel: Story = {
  render: () => (
    <main className={styles.stage}>
      <Tray>
        <TrayHeader icon={ListChecks} heading={<h2>Refunds batch 3</h2>} />
        <Card size="tight">
          <FoldRow
            variant="panel"
            label={<strong>Matched orders</strong>}
            count={18}
          >
            <div
              className={styles.orders}
              tabIndex={0}
              role="region"
              aria-label="Matched orders"
            >
              <ul className={styles.items} role="list">
                {orders.map(({ id, total }) => (
                  <li key={id}>
                    <span className={styles.itemTitle}>
                      <span className={styles.orderNumber}>#{id}</span> Order
                      matched
                    </span>
                    <span className={styles.orderNumber}>{total}</span>
                  </li>
                ))}
              </ul>
            </div>
          </FoldRow>
        </Card>
      </Tray>
    </main>
  ),
};
export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <ReviewStory phone />,
};
