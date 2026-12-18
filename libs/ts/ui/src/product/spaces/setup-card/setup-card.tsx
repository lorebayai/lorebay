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
import { CopyButton } from "../../../primitives/copy-button";
import { ClipboardCompletion } from "../../../primitives/copy-button/clipboard-completion";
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
  SetupStepsContent,
  type SetupActivity,
  type SetupStepsProps,
} from "./setup-steps";
import styles from "./setup-card.module.css";

export type SetupCardProps = Pick<
  SetupStepsProps,
  "data" | "plain" | "setupCardLine" | "defaultBringYourOwnOpen"
> & {
  /** Pass the current step from the reader's setup records. */
  step: "connect" | "join" | "optional" | "complete";
  goalHref?: string;
  connectHref?: string;
  joinPrompt?: string;
  focusAfterExit?: RefObject<HTMLElement | null>;
  onConnect?: () => void | Promise<void>;
  onJoinPromptCopied?: () => void;
  onHiddenChange?: (hidden: boolean) => void;
  defaultHidden?: boolean;
  headingLevel?: 2 | 3 | 4 | 5 | 6;
};

function afterFoldFocus(
  fold: HTMLElement | null,
  target: RefObject<HTMLElement | null> | undefined,
  stillApplies?: () => boolean,
) {
  const start = document.activeElement;
  const duration =
    fold && getComputedStyle(fold).transitionDuration.split(",")[0]?.trim();
  const delay = duration
    ? Number.parseFloat(duration) * (duration.endsWith("ms") ? 1 : 1000)
    : 0;
  let moved = false;
  function trackFocus(event: FocusEvent) {
    if (event.target !== start && event.target !== document.body) moved = true;
  }
  function finish() {
    cancel();
    if (!moved && (stillApplies?.() ?? true)) {
      target?.current?.focus({ preventScroll: true });
    }
  }
  function finishFold(event: TransitionEvent) {
    if (event.target === fold && event.propertyName === "grid-template-rows") {
      finish();
    }
  }
  function cancel() {
    window.clearTimeout(timer);
    document.removeEventListener("focusin", trackFocus);
    fold?.removeEventListener("transitionend", finishFold);
    fold?.removeEventListener("transitioncancel", finishFold);
  }
  document.addEventListener("focusin", trackFocus);
  fold?.addEventListener("transitionend", finishFold);
  fold?.addEventListener("transitioncancel", finishFold);
  const timer = window.setTimeout(finish, delay);
  return cancel;
}

export function SetupCard({
  step,
  joinPrompt = "",
  goalHref = "",
  connectHref = "",
  focusAfterExit,
  onConnect,
  onJoinPromptCopied,
  onHiddenChange,
  defaultHidden = false,
  headingLevel = 2,
  plain = false,
  ...steps
}: SetupCardProps) {
  const [displayedStep, setDisplayedStep] = useState(
    step === "complete" ? "join" : step,
  );
  if (step !== "complete" && step !== displayedStep) setDisplayedStep(step);

  const [hidden, setHidden] = useState(defaultHidden);
  const [activity, setActivity] = useState<SetupActivity>();
  const [copyPrompt, setCopyPrompt] = useState(() => ({ value: joinPrompt }));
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
  const busy = useRef<"connect" | typeof copyPrompt>(undefined);
  const copiedPrompt = useRef<typeof copyPrompt>(undefined);
  const currentPrompt = useRef(copyPrompt);
  if (copyPrompt.value !== joinPrompt) {
    setCopyPrompt({ value: joinPrompt });
    if (activity !== "connecting") setActivity(undefined);
    setManualPrompt(undefined);
    setMessage("");
    setAnnouncement("");
  }
  const complete = step === "complete";
  const collapsed = !plain && (hidden || complete);

  useLayoutEffect(() => {
    currentPrompt.current = copyPrompt;
    if (busy.current !== "connect") busy.current = undefined;
  }, [copyPrompt]);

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
    const joinedAfterCopy = copiedPrompt.current === copyPrompt;
    copiedPrompt.current = undefined;
    if (hidden) return;

    if (joinedAfterCopy)
      toaster(`${steps.data.agent} joined ${steps.data.space}.`);
    if (cardOwnsFocus) {
      return afterFoldFocus(fold.current, focusAfterExit);
    }
  }, [
    complete,
    focusAfterExit,
    hidden,
    copyPrompt,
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
      fold.current,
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
    busy.current = "connect";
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
      busy.current = undefined;
      setActivity(undefined);
    }
  }

  function finishCopy(result: "copied" | "failed") {
    if (currentPrompt.current !== copyPrompt || busy.current !== copyPrompt)
      return;
    busy.current = undefined;
    copiedPrompt.current = copyPrompt;
    if (result === "failed") {
      setActivity("waiting");
      setManualPrompt(joinPrompt);
    } else {
      setActivity("copied");
      setAnnouncement(`Join prompt copied. Paste it in ${steps.data.tool}.`);
    }
    void Promise.resolve()
      .then(onJoinPromptCopied)
      .catch(() => {
        if (currentPrompt.current === copyPrompt) {
          setMessage((current) =>
            [current, "Couldn’t advance setup. Try again."]
              .filter(Boolean)
              .join(" "),
          );
        }
      });
  }

  const count = displayedStep === "join" ? "1" : "0";
  const heading =
    plain || displayedStep === "optional"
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
                !plain && (
                  <Button
                    ref={hideButton}
                    variant="ghost"
                    size="sm"
                    onClick={hide}
                  >
                    Hide
                  </Button>
                )
              }
            />
            <Card>
              <SetupStepsContent
                {...steps}
                goalHref={goalHref}
                connectHref={connectHref}
                plain={plain}
                step={displayedStep}
                activity={activity}
                onConnect={
                  plain || !onConnect
                    ? undefined
                    : () => {
                        void connect();
                      }
                }
                joinAction={
                  <ClipboardCompletion value={finishCopy}>
                    <CopyButton
                      key={joinPrompt}
                      ref={actionRef}
                      text={joinPrompt}
                      variant="primary"
                      label="Copy the join prompt"
                      copiedLabel={
                        activity === "copied"
                          ? "Copied"
                          : "Copy the join prompt"
                      }
                      failedLabel="Copy the join prompt"
                      disabled={activity === "copying" || activity === "copied"}
                      aria-busy={activity === "copying" || undefined}
                      focusableWhenDisabled
                      announce={false}
                      onClick={(event) => {
                        if (busy.current || activity === "copied") {
                          event.preventDefault();
                          return;
                        }
                        busy.current = copyPrompt;
                        setMessage("");
                        setManualPrompt(undefined);
                        setAnnouncement("");
                        setActivity("copying");
                      }}
                    />
                  </ClipboardCompletion>
                }
                actionRef={actionRef}
                message={message}
                manualPrompt={
                  manualPrompt === joinPrompt ? manualPrompt : undefined
                }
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
