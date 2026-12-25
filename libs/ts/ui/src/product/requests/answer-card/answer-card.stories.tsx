import type { Meta, StoryObj } from "@storybook/react-vite";
import { Inbox as InboxIcon } from "lucide-react";
import {
  useEffectEvent,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { ProposalCardDetail } from "../../goals/proposal-card";
import { launchProposal } from "../../goals/proposal-card/proposal-card.fixtures";
import { rightToLeft } from "../../story-data/right-to-left";
import type { AnswerPick } from "../answer-options";
import { RequestChip } from "../request-chip";
import { RequestRowHeld } from "../request-row";
import {
  AnswerCard,
  type AnswerCardOptions,
  type AnswerCardRequest,
} from "./answer-card";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { frames, type FrameId } from "./answer-card.fixtures";
import { AnswerCardPanel } from "./answer-card-panel";
import styles from "./answer-card-stories.module.css";

const meta = {
  title: "Product/Requests/AnswerCard",
  component: AnswerCard,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof AnswerCard>;

export default meta;
type Story = StoryObj;

const inboxOrder = [
  "question",
  "approval",
  "review",
  "goal",
  "already",
] as const;
const holdMilliseconds = 10_000;

type Held = { pick: AnswerPick; expires: number };

function HeldDecision({
  held,
  onUndo,
  undoRef,
}: {
  held: Held;
  onUndo: () => void;
  undoRef: RefObject<HTMLButtonElement | null>;
}) {
  useLayoutEffect(() => {
    undoRef.current?.focus({ preventScroll: true });
  }, [undoRef]);

  const { option, text } = held.pick;
  const outcome = option.outcome;
  const verb = outcome?.verb ?? "Answered";
  const subject = outcome ? outcome.subject : text ? `“${text}”` : option.label;
  const reason = outcome && text ? ` · “${text}”` : "";
  return (
    <RequestRowHeld
      className={styles.held}
      variant="line"
      verb={subject ? verb : `${verb}${reason}`}
      detail={subject && `${subject}${reason}`}
      until={performance.timeOrigin + held.expires}
      undoRef={undoRef}
      onUndo={onUndo}
    />
  );
}

function InboxStage({
  initial,
  phone = false,
}: {
  initial: FrameId;
  phone?: boolean;
}) {
  const [frameId, setFrameId] = useState(initial);
  const [open, setOpen] = useState(true);
  const [held, setHeld] = useState(() => new Map<string, Held>());
  const activeHolds = useRef(held);
  const [recorded, setRecorded] = useState<Record<string, AnswerPick>>({});
  const [announcement, setAnnouncement] = useState("");
  const focusAfterChange = useRef<"result" | { option: string }>(undefined);
  const returnFocus = useRef<HTMLElement>(null);
  const panel = useRef<HTMLElement>(null);
  const undoButton = useRef<HTMLButtonElement>(null);
  const rowButtons = useRef(new Map<FrameId, HTMLButtonElement>());
  const frame = frames[frameId];
  const requestId = frame.request.id;
  const options: AnswerCardOptions | undefined =
    "answerOptions" in frame ? frame.answerOptions : undefined;
  const pending =
    options?.initialState || options?.alreadyAnswered
      ? undefined
      : held.get(requestId);
  const receipt = recorded[requestId];

  function resolve(id: string, entry: Held, undoRequested = false) {
    if (activeHolds.current.get(id) !== entry) return;
    const next = new Map(activeHolds.current);
    next.delete(id);
    activeHolds.current = next;
    setHeld(next);

    if (undoRequested && performance.now() < entry.expires) {
      focusAfterChange.current = { option: entry.pick.option.id };
      setAnnouncement("Undone");
      return;
    }
    if (id === requestId && undoButton.current?.matches(":focus")) {
      focusAfterChange.current = "result";
    }
    setRecorded((previous) => ({ ...previous, [id]: entry.pick }));
  }

  const resolveFromTimer = useEffectEvent(resolve);

  useLayoutEffect(() => {
    let cancelled = false;
    const cancelTimers = Array.from(held, ([id, entry]) => {
      let timer: number;
      function waitForDeadline() {
        if (cancelled || activeHolds.current.get(id) !== entry) return;
        const remaining = entry.expires - performance.now();
        if (remaining <= 0) resolveFromTimer(id, entry);
        else timer = window.setTimeout(waitForDeadline, Math.ceil(remaining));
      }
      waitForDeadline();
      return () => {
        window.clearTimeout(timer);
      };
    });
    return () => {
      cancelled = true;
      for (const cancel of cancelTimers) cancel();
    };
  }, [held]);

  useLayoutEffect(() => {
    const next = focusAfterChange.current;
    focusAfterChange.current = undefined;
    if (!next) return;
    const target =
      next === "result"
        ? panel.current?.querySelector<HTMLElement>("[data-answer-result]")
        : [
            ...(panel.current?.querySelectorAll<HTMLElement>(
              "[data-answer-option]",
            ) ?? []),
          ].find((element) => element.dataset.answerOption === next.option);
    target?.focus({ preventScroll: true });
  }, [pending, receipt]);

  function select(id: FrameId, from?: HTMLElement) {
    returnFocus.current =
      rowButtons.current.get(id === "answered" ? "question" : id) ??
      from ??
      null;
    setFrameId(id);
    setOpen(true);
  }

  const selector = (
    <div className={styles.selectLine}>
      <span>Request</span>
      <SegmentedControl
        aria-label="Request"
        className={styles.selector}
        value={frameId}
        onValueChange={(value) => {
          if (value && Object.hasOwn(frames, value)) {
            const active = document.activeElement;
            select(
              value as FrameId,
              active instanceof HTMLElement ? active : undefined,
            );
          }
        }}
      >
        {Object.entries(frames).map(([id, choice]) => (
          <SegmentedControlItem
            key={id}
            value={id}
            ref={(item) => {
              if (
                item &&
                frameId === "worst" &&
                id === frameId &&
                item.getClientRects().length &&
                !returnFocus.current?.isConnected
              ) {
                returnFocus.current = item;
              }
            }}
          >
            {choice.label}
          </SegmentedControlItem>
        ))}
      </SegmentedControl>
    </div>
  );

  const list = (
    <div className={phone ? undefined : styles.listStage}>
      <div className={styles.phoneSelector}>{selector}</div>
      <Tray>
        <TrayHeader
          icon={InboxIcon}
          heading={<h2>Inbox · Waiting on you</h2>}
        />
        <Card>
          <ul className={styles.list} role="list">
            {inboxOrder.map((id) => {
              const request: AnswerCardRequest = frames[id].request;
              const isOpen = open && request.id === frame.request.id;
              return (
                <li key={id}>
                  <button
                    type="button"
                    className={styles.row}
                    data-open={isOpen || undefined}
                    ref={(button) => {
                      if (button) {
                        rowButtons.current.set(id, button);
                        if (
                          request.id === frame.request.id &&
                          !returnFocus.current?.isConnected
                        ) {
                          returnFocus.current = button;
                        }
                      } else {
                        rowButtons.current.delete(id);
                      }
                    }}
                    onClick={(event) => {
                      select(id, event.currentTarget);
                    }}
                  >
                    <span className={styles.kinds}>
                      <RequestChip
                        kind={request.kind}
                        blocking={request.blocking}
                      />
                      <span className={styles.rowMeta}>{request.age}</span>
                    </span>
                    <span>“{request.question}”</span>
                    <span className={styles.rowMeta}>
                      {request.space}
                      {request.target && (
                        <>
                          {" "}
                          · {request.target.objectKey} {request.target.title}
                        </>
                      )}
                    </span>
                  </button>
                </li>
              );
            })}
          </ul>
        </Card>
      </Tray>
    </div>
  );

  const answerOptions: AnswerCardOptions | undefined =
    options &&
    (options.initialState || options.alreadyAnswered
      ? options
      : receipt
        ? {
            options: options.options,
            initialState: { kind: "recorded", pick: receipt, time: "10:24 AM" },
          }
        : {
            options: options.options,
            onPick: (pick) => {
              setAnnouncement("");
              const expires = performance.now() + holdMilliseconds;
              const next = new Map(activeHolds.current).set(requestId, {
                pick,
                expires,
              });
              activeHolds.current = next;
              setHeld(next);
            },
          });

  const Stage = phone ? "div" : "main";
  return (
    <Stage
      className={styles.preview}
      role={phone && open ? "main" : undefined}
      ref={(element: HTMLElement | null) => {
        panel.current = element;
      }}
    >
      <div className={styles.desktopSelector}>{selector}</div>
      <AnswerCardPanel
        card={{
          request: frame.request,
          answerOptions,
          proposalDetail:
            frameId === "goal" ? (
              <ProposalCardDetail
                agent={launchProposal.agent}
                change={launchProposal.change}
                rationale={launchProposal.rationale}
              />
            ) : undefined,
          decision: pending && (
            <HeldDecision
              held={pending}
              undoRef={undoButton}
              onUndo={() => {
                resolve(requestId, pending, true);
              }}
            />
          ),
        }}
        open={open}
        contentKey={frameId}
        onOpenChange={setOpen}
        list={
          phone ? (
            <PhoneStoryShell tab="Inbox" inbox={5} covered={open}>
              {list}
            </PhoneStoryShell>
          ) : (
            list
          )
        }
        returnFocus={returnFocus}
      />
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </Stage>
  );
}

export const Question: Story = {
  tags: ["rtl"],
  render: () => <InboxStage initial="question" />,
};
export const Approval: Story = {
  tags: ["rtl"],
  render: () => <InboxStage initial="approval" />,
};
export const Review: Story = { render: () => <InboxStage initial="review" /> };
export const GoalDecision: Story = {
  render: () => <InboxStage initial="goal" />,
};
export const Answered: Story = {
  render: () => <InboxStage initial="answered" />,
};
export const AlreadyAnswered: Story = {
  render: () => <InboxStage initial="already" />,
};
export const WorstCase: Story = {
  render: () => <InboxStage initial="worst" />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <InboxStage initial="question" phone />,
};

const arabic = rightToLeft.request;

function ArabicCards() {
  const { request } = frames.question;
  return (
    <main className={styles.preview}>
      <Card>
        <AnswerCard
          request={{
            ...request,
            kind: "Question",
            question: arabic.question,
            why: arabic.why,
            meanwhile: arabic.meanwhile,
            fallback: arabic.fallback,
          }}
          answerOptions={{
            options: arabic.options.map((label) => ({ id: label, label })),
          }}
        />
      </Card>
      <Card>
        <AnswerCard
          {...frames.approval}
          request={{
            ...frames.approval.request,
            question: arabic.question,
          }}
        />
      </Card>
    </main>
  );
}

export const RightToLeft: Story = {
  globals: { direction: "rtl" },
  render: () => <ArabicCards />,
};

export const RightToLeftPhone: Story = {
  globals: { ...Phone.globals, direction: "rtl" },
  render: () => <ArabicCards />,
};
