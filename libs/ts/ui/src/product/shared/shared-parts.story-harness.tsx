import { personInitials } from "./person-initials";
import type { Decorator } from "@storybook/react-vite";
import { ChevronLeft, ChevronRight } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "../../primitives/dialog";
import { IconButton } from "../../primitives/icon-button";
import { Button } from "../../primitives/button";
import { CopyButton } from "../../primitives/copy-button";
import { Tile } from "../../primitives/tile";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { HarnessLogo } from "../agents/harness-logo";
import { agent, world } from "../story-data/world";
import { Dock } from "./dock";
import { WaitingCard, type WaitingAction } from "./waiting-card";
import styles from "./shared-parts.story-harness.module.css";

export function fixture<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "The shared story frames need work records so their parts have context.",
    );
  return value;
}

export const goal = fixture(world.goals[0]);
export const task = fixture(world.tasks[1]);
export const entry = fixture(world.knowledge[0]);
export const longName = world.worstCase.longNonLatinName;
export const longWord = "uninterrupted".repeat(8);
export const phoneViewport = { viewport: { value: "phone", isRotated: false } };

export const sharedFrame: Decorator = (Story, context) => (
  <main className={styles.frame}>
    <VisuallyHidden render={<h1 />}>{context.name}</VisuallyHidden>
    <div className={styles.specimen}>
      <Story />
    </div>
  </main>
);

export const coverFrame: Decorator = (Story) => (
  <div className={styles.cover}>
    <Story />
  </div>
);

export const enlargedFrame: Decorator = (Story) => (
  <div className={styles.enlarged}>
    <Story />
  </div>
);

type StoryObject = "goal" | "task" | "library";

function requestFor(object: StoryObject) {
  if (object === "goal") {
    return {
      subject: goal.agent,
      title: "Approve the extra review time?",
      short: "Review time",
    };
  }
  if (object === "task") {
    return {
      subject: task.agent,
      title: "Approve this invoice?",
      short: task.title,
    };
  }
  return {
    subject: entry.by,
    title: "Review parts of the refund policy",
    short: "asks for review",
  };
}

export function WaitingExample({
  object,
  phone,
  worst,
  initiallyAnswered,
  initiallyEmpty,
  multiple,
  direct,
  handoff,
  settled,
  copy,
}: {
  object: StoryObject;
  phone?: boolean;
  worst?: boolean;
  initiallyAnswered?: boolean;
  initiallyEmpty?: boolean;
  multiple?: boolean;
  direct?: boolean;
  handoff?: boolean;
  settled?: boolean;
  copy?: boolean;
}) {
  const root = useRef<HTMLDivElement>(null);
  const [answered, setAnswered] = useState(initiallyAnswered ?? false);
  const [second, setSecond] = useState(false);
  const [deciding, setDeciding] = useState(false);
  const [sheetOpen, setSheetOpen] = useState(false);
  const feedback = useRef<"answer" | "undo" | "next">(undefined);
  const request = requestFor(second ? "task" : object);
  const name = worst ? longName : request.subject;
  const subtitle = settled
    ? "Answered"
    : copy
      ? "Continue in chat"
      : "Waiting on you · 2 h";
  const actor = agent(request.subject);
  const subject = (
    <>
      {name}{" "}
      <HarnessLogo
        harness={actor?.harness}
        namedBy={name}
        size="row"
        presentation="nested"
      />
    </>
  );
  const answer = () => {
    setAnswered(true);
    feedback.current = "answer";
  };

  useLayoutEffect(() => {
    if (feedback.current === "answer") {
      root.current
        ?.querySelector<HTMLElement>("[data-decision-receipt]")
        ?.focus();
    }
    if (feedback.current === "undo" || feedback.current === "next") {
      root.current
        ?.querySelector<HTMLElement>(
          phone ? "[data-decision-dock-button]" : "[data-waiting-title]",
        )
        ?.focus();
    }
    feedback.current = undefined;
  }, [answered, phone, second]);

  const action: WaitingAction | undefined =
    answered || initiallyEmpty
      ? undefined
      : {
          id: second ? "second" : "first",
          actor: <Tile size="sm" letter={personInitials(name, 1)} />,
          lead: <>{subject} asks</>,
          title: worst ? longWord : request.title,
          short:
            object === "library" || worst ? (
              <>
                {subject} {worst ? longWord : request.short}
              </>
            ) : (
              request.short
            ),
          heading: settled
            ? "Answered"
            : copy
              ? "Continue in chat"
              : "Waiting on you",
          offer: copy,
          settled,
          openLabel: settled
            ? "View decision"
            : copy
              ? `Copy a prompt for ${name}`
              : "Review",
          copyText: copy ? `Finish ${request.short}, then stop.` : undefined,
          openDirect: direct ? answer : undefined,
          detail:
            object === "goal" ? "The review adds two working days." : undefined,
          subtitle,
          actions: settled ? (
            <p role="status">Answered Dec 12</p>
          ) : copy ? (
            <CopyButton
              variant="primary"
              text={`Finish ${request.short}, then stop.`}
              label={`Copy a prompt for ${name}`}
              copiedLabel="Copied"
              failureAnnouncement=""
            />
          ) : (
            <>
              <Button
                variant="primary"
                data-opens-decision={handoff || undefined}
                onClick={() => {
                  if (handoff) setDeciding(true);
                  else answer();
                }}
              >
                {object === "library" ? "Review changes" : "Approve"}
              </Button>
              {object !== "library" && (
                <Button onClick={answer}>Decline</Button>
              )}
            </>
          ),
        };
  const receipt = answered
    ? {
        text: "Decision recorded",
        onUndo: () => {
          setAnswered(false);
          feedback.current = "undo";
        },
      }
    : undefined;
  const pager = multiple && (
    <IconButton
      size="sm"
      label={second ? "Previous request" : "Next request"}
      icon={second ? ChevronLeft : ChevronRight}
      onClick={() => {
        setSecond(!second);
        if (!phone) feedback.current = "next";
      }}
    />
  );

  return (
    <div ref={root} className={phone ? styles.phone : undefined}>
      {phone ? (
        <Dock
          open={settled ? sheetOpen : undefined}
          onOpenChange={settled ? setSheetOpen : undefined}
          action={action}
          pager={pager}
          count={multiple ? "2" : undefined}
          receipt={receipt}
          modalOpen={deciding}
          animate={multiple}
          sheetVariant={object === "library" ? "anchored" : "question"}
          sheetContext={object === "library" ? subtitle : undefined}
        />
      ) : (
        <WaitingCard
          action={action}
          pager={pager}
          receipt={receipt}
          animate={multiple}
          variant={object === "library" ? "bar" : "card"}
        />
      )}
      {handoff && (
        <Dialog open={deciding} onOpenChange={setDeciding} presentation="sheet">
          <DialogBackdrop />
          <DialogContent
            initialFocus="[data-decision-cancel]"
            finalFocus={() =>
              root.current?.querySelector<HTMLElement>(
                "[data-decision-dock-button]",
              )
            }
          >
            <DialogHeader>
              <DialogTitle>Confirm the decision</DialogTitle>
            </DialogHeader>
            <DialogFooter>
              <DialogClose data-decision-cancel="" render={<Button />}>
                Cancel
              </DialogClose>
              <DialogClose
                render={<Button variant="primary" />}
                onClick={answer}
              >
                Confirm
              </DialogClose>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      )}
    </div>
  );
}
