"use client";

import { Flag } from "lucide-react";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
} from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { CopyButton } from "../../../primitives/copy-button";
import { ClipboardCompletion } from "../../../primitives/copy-button/clipboard-completion";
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
  | "data"
  | "plain"
  | "size"
  | "connected"
  | "setupCardLine"
  | "defaultBringYourOwnOpen"
> & {
  /** Pass the current step from the reader's setup records. */
  step: "connect" | "join" | "optional";
  goalHref?: string;
  connectHref?: string;
  joinPrompt?: string;
  onConnect?: () => void | Promise<void>;
  onJoinPromptCopied?: () => void;
  /** Draws Hide in the header. */
  onHide?: () => void;
  hiding?: boolean;
  headingLevel?: 2 | 3 | 4 | 5 | 6;
};

export function SetupCard({
  step,
  size,
  joinPrompt = "",
  goalHref = "",
  connectHref = "",
  onConnect,
  onJoinPromptCopied,
  onHide,
  hiding,
  headingLevel = 2,
  plain = false,
  ...steps
}: SetupCardProps) {
  const [activity, setActivity] = useState<SetupActivity>();
  const [copyPrompt, setCopyPrompt] = useState(() => ({ value: joinPrompt }));
  const [message, setMessage] = useState("");
  const [manualPrompt, setManualPrompt] = useState<string>();
  const [announcement, setAnnouncement] = useState("");
  const [announcedStep, setAnnouncedStep] = useState(step);
  const nextAction = useRef<HTMLButtonElement>(null);
  // An optional card asks for the prompt once connected, without changing step.
  const joining =
    step === "join" || (step === "optional" && Boolean(steps.connected));
  const wasJoining = useRef(joining);
  const outgoingActionOwnedFocus = useRef(false);
  const busy = useRef<"connect" | typeof copyPrompt>(undefined);
  const currentPrompt = useRef(copyPrompt);
  if (copyPrompt.value !== joinPrompt) {
    setCopyPrompt({ value: joinPrompt });
    if (activity !== "connecting") setActivity(undefined);
    setManualPrompt(undefined);
    setMessage("");
    setAnnouncement("");
  }
  if (announcedStep !== step) {
    setAnnouncedStep(step);
    if (announcedStep === "connect" && step === "join") {
      setAnnouncement("Connected. Step 2 of 2: paste the join prompt.");
    }
  }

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
    if (joining === wasJoining.current) return;
    wasJoining.current = joining;
    const actionOwnedFocus = outgoingActionOwnedFocus.current;
    outgoingActionOwnedFocus.current = false;
    if (
      joining &&
      actionOwnedFocus &&
      document.activeElement === document.body
    ) {
      nextAction.current?.focus({ preventScroll: true });
    }
  }, [joining]);

  async function connect() {
    if (busy.current || !onConnect) return;
    busy.current = "connect";
    setMessage("");
    setActivity("connecting");
    try {
      await onConnect();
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

  const count = step === "join" ? "1" : "0";
  const heading =
    plain || step === "optional"
      ? "Get started"
      : `Get started · ${count} of 2`;
  const Heading = `h${String(headingLevel)}` as `h${typeof headingLevel}`;

  return (
    <>
      <Tray aria-label="Get started" className={styles.tray}>
        <TrayHeader
          icon={Flag}
          heading={<Heading className={styles.heading}>{heading}</Heading>}
          actions={
            !plain &&
            onHide && (
              <Button
                variant="ghost"
                size="sm"
                loading={hiding}
                onClick={onHide}
              >
                Hide
              </Button>
            )
          }
        />
        <Card>
          <SetupStepsContent
            {...steps}
            size={size}
            card={size !== undefined}
            goalHref={goalHref}
            connectHref={connectHref}
            plain={plain}
            step={step}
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
                  size={size ? "sm" : undefined}
                  label="Copy the join prompt"
                  copiedLabel={
                    activity === "copied" ? "Copied" : "Copy the join prompt"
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
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </>
  );
}
