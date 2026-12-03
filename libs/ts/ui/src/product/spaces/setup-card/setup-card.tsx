"use client";

import { Flag } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type RefObject,
} from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  Toast,
  ToastAction,
  ToastRegion,
  ToastTitle,
  createToaster,
} from "../../../primitives/toast";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import {
  SetupSteps,
  type SetupActivity,
  type SetupStepsProps,
} from "./setup-steps";
import styles from "./setup-card.module.css";

export type SetupCardProps = Pick<
  SetupStepsProps,
  | "data"
  | "goalHref"
  | "connectHref"
  | "setupCardLine"
  | "defaultBringYourOwnOpen"
> & {
  /** Pass the current step from the reader's setup records. */
  step: "connect" | "join" | "optional" | "complete";
  joinPrompt: string;
  focusAfterExit: RefObject<HTMLElement | null>;
  onConnect?: () => void | Promise<void>;
  onJoinPromptCopied?: () => void;
  onHiddenChange?: (hidden: boolean) => void;
  defaultHidden?: boolean;
  headingLevel?: 2 | 3 | 4 | 5 | 6;
};

function reducedMotion() {
  return (
    document.documentElement.dataset.motion === "reduce" ||
    window.matchMedia("(prefers-reduced-motion: reduce)").matches
  );
}

function afterFoldFocus(
  target: RefObject<HTMLElement | null>,
  stillApplies?: () => boolean,
) {
  const start = document.activeElement;
  let moved = false;
  function trackFocus(event: FocusEvent) {
    if (event.target !== start && event.target !== document.body) moved = true;
  }
  document.addEventListener("focusin", trackFocus);
  const timer = window.setTimeout(
    () => {
      document.removeEventListener("focusin", trackFocus);
      if (!moved && (stillApplies?.() ?? true)) {
        target.current?.focus({ preventScroll: true });
      }
    },
    reducedMotion() ? 0 : 260,
  );
  return () => {
    window.clearTimeout(timer);
    document.removeEventListener("focusin", trackFocus);
  };
}

export function SetupCard({
  step,
  joinPrompt,
  focusAfterExit,
  onConnect,
  onJoinPromptCopied,
  onHiddenChange,
  defaultHidden = false,
  headingLevel = 2,
  ...steps
}: SetupCardProps) {
  const [displayedStep, setDisplayedStep] = useState(
    step === "complete" ? "join" : step,
  );
  if (step !== "complete" && step !== displayedStep) setDisplayedStep(step);

  const [hidden, setHidden] = useState(defaultHidden);
  const [activity, setActivity] = useState<SetupActivity>();
  const [message, setMessage] = useState("");
  const [manualPrompt, setManualPrompt] = useState<string>();
  const [announcement, setAnnouncement] = useState("");
  const [toaster] = useState(() => createToaster({ duration: 10_000 }));
  const fold = useRef<HTMLDivElement>(null);
  const hideButton = useRef<HTMLButtonElement>(null);
  const nextAction = useRef<HTMLButtonElement>(null);
  const previousStep = useRef(step);
  const outgoingActionOwnedFocus = useRef(false);
  const visibilityFocus = useRef<"hide" | "undo" | undefined>(undefined);
  const hideToast = useRef<string | undefined>(undefined);
  const busy = useRef(false);
  const copiedPrompt = useRef(false);
  const complete = step === "complete";
  const collapsed = hidden || complete;

  const actionRef = useCallback((node: HTMLButtonElement | null) => {
    if (!node && nextAction.current) {
      outgoingActionOwnedFocus.current =
        nextAction.current === document.activeElement;
    }
    nextAction.current = node;
  }, []);

  useEffect(
    () => () => {
      toaster.dismiss();
    },
    [toaster],
  );

  useEffect(() => {
    if (activity !== "copied") return;
    const timer = window.setTimeout(() => {
      setActivity("waiting");
    }, 1600);
    return () => {
      window.clearTimeout(timer);
    };
  }, [activity]);

  useLayoutEffect(() => {
    if (step === previousStep.current) return;
    const prior = previousStep.current;
    previousStep.current = step;
    const actionOwnedFocus = outgoingActionOwnedFocus.current;
    outgoingActionOwnedFocus.current = false;
    const active = document.activeElement;
    const cardOwnsFocus = fold.current?.contains(active);
    if (
      step === "join" &&
      prior === "connect" &&
      !hidden &&
      actionOwnedFocus &&
      (active === document.body || cardOwnsFocus)
    ) {
      nextAction.current?.focus({ preventScroll: true });
    }
    if (!complete) return;

    visibilityFocus.current = undefined;
    if (hideToast.current) {
      toaster.dismiss(hideToast.current);
      hideToast.current = undefined;
    }
    const joinedAfterCopy = copiedPrompt.current;
    copiedPrompt.current = false;
    if (hidden) return;

    if (joinedAfterCopy)
      toaster(`${steps.data.agent} joined ${steps.data.space}.`);
    if (cardOwnsFocus) {
      return afterFoldFocus(focusAfterExit);
    }
  }, [
    complete,
    focusAfterExit,
    hidden,
    step,
    steps.data.agent,
    steps.data.space,
    toaster,
  ]);

  useEffect(() => {
    const intent = visibilityFocus.current;
    visibilityFocus.current = undefined;
    if (complete || !intent) return;
    return afterFoldFocus(
      intent === "hide" ? focusAfterExit : hideButton,
      () => previousStep.current !== "complete",
    );
  }, [complete, focusAfterExit, hidden]);

  function hide() {
    if (complete) return;
    visibilityFocus.current = "hide";
    setHidden(true);
    onHiddenChange?.(true);
    hideToast.current = toaster("Get started is hidden.", {
      action: {
        label: "Undo",
        onAction: () => {
          if (previousStep.current === "complete") return;
          visibilityFocus.current = "undo";
          hideToast.current = undefined;
          setHidden(false);
          onHiddenChange?.(false);
        },
      },
    });
  }

  async function connect() {
    if (busy.current || !onConnect) return;
    busy.current = true;
    setMessage("");
    setActivity("connecting");
    try {
      await onConnect();
      setAnnouncement(
        `${steps.data.tool} is connected. Step 2 of 2: paste the join prompt.`,
      );
    } catch {
      setMessage("Couldn’t connect your tool. Try again.");
    } finally {
      busy.current = false;
      setActivity(undefined);
    }
  }

  async function copy() {
    if (busy.current || activity === "copied") return;
    busy.current = true;
    const resumeActivity = activity === "waiting" ? activity : undefined;
    setMessage("");
    setManualPrompt(undefined);
    setActivity("copying");
    try {
      await navigator.clipboard.writeText(joinPrompt);
    } catch {
      setActivity(resumeActivity);
      setMessage("Couldn’t copy the join prompt. Copy it from below.");
      setManualPrompt(joinPrompt);
      return;
    } finally {
      busy.current = false;
    }
    copiedPrompt.current = true;
    setActivity("copied");
    setAnnouncement(`Join prompt copied. Paste it in ${steps.data.tool}.`);
    onJoinPromptCopied?.();
  }

  const count = displayedStep === "join" ? "1" : "0";
  const heading =
    displayedStep === "optional"
      ? "Get started"
      : `Get started · ${count} of 2`;
  const Heading = `h${String(headingLevel)}` as `h${typeof headingLevel}`;

  return (
    <>
      <div
        ref={fold}
        className={styles.fold}
        data-collapsed={collapsed ? "" : undefined}
        inert={collapsed}
      >
        <div className={styles.foldContent}>
          <Tray aria-label="Get started">
            <TrayHeader
              icon={Flag}
              heading={<Heading className={styles.heading}>{heading}</Heading>}
              actions={
                <Button
                  ref={hideButton}
                  variant="ghost"
                  size="sm"
                  onClick={hide}
                >
                  Hide
                </Button>
              }
            />
            <Card>
              <SetupSteps
                {...steps}
                step={displayedStep}
                activity={activity}
                onConnect={
                  onConnect &&
                  (() => {
                    void connect();
                  })
                }
                onCopy={() => {
                  void copy();
                }}
                actionRef={actionRef}
                message={message}
                manualPrompt={manualPrompt}
              />
            </Card>
          </Tray>
        </div>
      </div>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      <ToastRegion toaster={toaster} align="center">
        {() => (
          <Toast>
            <ToastTitle />
            <ToastAction />
          </Toast>
        )}
      </ToastRegion>
    </>
  );
}
