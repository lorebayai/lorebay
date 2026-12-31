"use client";

import { useTranslations } from "#translator";
import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useId,
  type ReactNode,
  useRef,
  useState,
} from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import { CopyButton } from "../../../primitives/copy-button";
import { ClipboardCompletion } from "../../../primitives/copy-button/clipboard-completion";
import { Spinner } from "../../../primitives/spinner";
import { Seal } from "../../../brand/seal";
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
  | "plain"
  | "size"
  | "connected"
  | "setupCardLine"
  | "defaultBringYourOwnOpen"
  | "tools"
  | "onSelectTool"
  | "moreContent"
  | "onSetGoal"
  | "offline"
> & {
  /** Pass the current step from the reader's setup records. */
  step: "connect" | "join" | "optional";
  goalHref?: string;
  connectHref?: string;
  joinPrompt?: string;
  loading?: boolean;
  loadingLabel?: string;
  error?: string;
  retryLabel?: string;
  onRetry?: () => void;
  onConnect?: () => void | Promise<void>;
  onJoinPromptCopied?: () => void;
  solo?: boolean;
  title?: ReactNode;
  description?: ReactNode;
  joinContent?: ReactNode;
  belowCard?: ReactNode;
  headingLevel?: 1 | 2 | 3 | 4 | 5 | 6;
};

export function SetupCard({
  step,
  size,
  joinPrompt = "",
  loading = false,
  loadingLabel,
  error,
  retryLabel,
  onRetry,
  goalHref = "",
  connectHref = "",
  onConnect,
  onJoinPromptCopied,
  solo,
  title,
  description,
  joinContent,
  belowCard,
  offline,
  headingLevel = solo ? 1 : 2,
  plain = false,
  ...steps
}: SetupCardProps) {
  const t = useTranslations();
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
      setAnnouncement(t("ui.spaces.setup.connectedAnnounce"));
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
      setMessage(t("ui.spaces.setup.connectFailed"));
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
      setAnnouncement(
        t("ui.spaces.setup.copiedAnnounce", {
          tool: `\u2068${steps.data.tool}\u2069`,
        }),
      );
    }
    void Promise.resolve()
      .then(onJoinPromptCopied)
      .catch(() => {
        if (currentPrompt.current === copyPrompt) {
          setMessage((current) =>
            current
              ? t("ui.spaces.setup.connectAndAdvanceFailed")
              : t("ui.spaces.setup.advanceFailed"),
          );
        }
      });
  }

  const headingId = useId();
  const Heading = `h${String(headingLevel)}` as `h${typeof headingLevel}`;

  return (
    <>
      <section
        className={styles.setup}
        data-solo={solo || undefined}
        data-phone={size === "S" || undefined}
        aria-labelledby={headingId}
      >
        {solo && <Seal pose="welcome" className={styles.seal} />}
        <Heading className={styles.heading} id={headingId} dir="auto">
          {title ??
            (solo
              ? t("ui.spaces.setup.connectTool")
              : t("ui.spaces.setup.title"))}
        </Heading>
        {description && <p className={styles.description}>{description}</p>}
        <Card className={styles.card}>
          <SetupSteps
            {...steps}
            solo={solo}
            size={size}
            offline={offline}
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
              joinContent ??
              (error ? (
                onRetry && retryLabel ? (
                  <Button
                    ref={actionRef}
                    variant="secondary"
                    size={size === "S" ? "touch" : "md"}
                    disabled={offline}
                    onClick={onRetry}
                  >
                    {retryLabel}
                  </Button>
                ) : undefined
              ) : loading ? (
                <span className={styles.pending} role="status">
                  <Spinner aria-hidden="true" className={styles.spinner} />
                  {loadingLabel}
                </span>
              ) : (
                <ClipboardCompletion value={finishCopy}>
                  <CopyButton
                    key={joinPrompt}
                    ref={actionRef}
                    text={joinPrompt}
                    variant="primary"
                    size={size === "S" ? "touch" : "md"}
                    label={t("ui.spaces.setup.copyPrompt")}
                    copiedLabel={
                      activity === "copied"
                        ? t("ui.spaces.setup.copied")
                        : t("ui.spaces.setup.copyPrompt")
                    }
                    failedLabel={t("ui.spaces.setup.copyPrompt")}
                    disabled={
                      offline ||
                      !joinPrompt ||
                      activity === "copying" ||
                      activity === "copied"
                    }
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
              ))
            }
            actionRef={actionRef}
            message={error ?? message}
            manualPrompt={
              !error && !loading && joinPrompt && manualPrompt === joinPrompt
                ? manualPrompt
                : undefined
            }
          />
        </Card>
        {belowCard}
      </section>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </>
  );
}
