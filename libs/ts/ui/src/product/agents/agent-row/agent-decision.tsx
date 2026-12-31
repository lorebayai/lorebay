import { useTranslations } from "#translator";
import { Check, Copy } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { Input } from "../../../primitives/input";
import { ManualCopy } from "../../shared/manual-copy";
import styles from "./agent-row.module.css";

export type AgentRowDecision =
  | {
      kind: "ask";
      id: string;
      question: string;
      options: readonly { label: string; disabled?: boolean }[];
      allowCustom?: boolean;
      /** Receives the answer after the 10-second undo window. */
      onAnswer: (answer: { text: string; custom: boolean }) => void;
    }
  | {
      kind: "copy";
      label: string;
      quote?: string;
      note?: string;
      /** The text `onCopy` copies, shown for copying by hand when the clipboard refuses it. */
      prompt?: string;
      onCopy: () => Promise<void> | void;
    }
  | { kind: "quote"; quote: string; age?: string };

type Answer = { text: string; custom: boolean };

const undoWindow = 10_000;

function DecisionCopy({
  decision,
}: {
  decision: Extract<AgentRowDecision, { kind: "copy" }>;
}) {
  const t = useTranslations();
  const [copyState, setCopyState] = useState<"ready" | "copied" | "failed">(
    "ready",
  );
  const [manualAttempt, setManualAttempt] = useState(0);

  useEffect(() => {
    if (copyState !== "copied") return;
    const timer = window.setTimeout(() => {
      setCopyState("ready");
    }, 1600);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copyState]);

  return (
    <div className={styles.decisionBody}>
      {decision.quote && (
        <p className={styles.reason}>
          <q>{decision.quote}</q>
        </p>
      )}
      <div className={styles.actions}>
        <Button
          leadingIcon={Copy}
          className={styles.action}
          successLabel={t("ui.agents.agentDecision.copied")}
          successful={copyState === "copied"}
          onClick={async () => {
            setCopyState("ready");
            try {
              await decision.onCopy();
              setCopyState("copied");
            } catch {
              setManualAttempt((attempt) => attempt + 1);
              setCopyState("failed");
            }
          }}
        >
          {decision.label}
        </Button>
        {decision.note && <span className={styles.note}>{decision.note}</span>}
      </div>
      <span className={styles.announcement} role="status">
        {copyState === "copied"
          ? t("ui.agents.agentDecision.copiedAnnouncement")
          : copyState === "failed" && !decision.prompt
            ? t("ui.agents.agentDecision.copyFailed")
            : ""}
      </span>
      {copyState === "failed" && decision.prompt && (
        <ManualCopy
          key={manualAttempt}
          value={decision.prompt}
          label={t("ui.agents.agentDecision.promptToCopyByHand")}
        />
      )}
    </div>
  );
}

function DecisionAsk({
  name,
  decision,
  questionId,
  onComplete,
}: {
  name: string;
  decision: Extract<AgentRowDecision, { kind: "ask" }>;
  questionId: string;
  onComplete: (id: string, restoreFocus: boolean) => void;
}) {
  const t = useTranslations();
  const [answer, setAnswer] = useState<Answer>();
  const [expired, setExpired] = useState(false);
  const [writing, setWriting] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const timer = useRef<number | undefined>(undefined);
  const restoreFocus = useRef<"custom" | "first" | undefined>(undefined);
  const customButton = useRef<HTMLButtonElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const undoButton = useRef<HTMLButtonElement>(null);
  const firstAnswer = useRef<HTMLButtonElement>(null);

  useLayoutEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );

  useLayoutEffect(() => {
    if (answer) {
      undoButton.current?.focus({ preventScroll: true });
    } else if (writing) {
      input.current?.focus({ preventScroll: true });
    } else if (restoreFocus.current) {
      const target =
        restoreFocus.current === "custom" ? customButton : firstAnswer;
      target.current?.focus({ preventScroll: true });
      restoreFocus.current = undefined;
    }
  }, [answer, writing]);

  function record(next: Answer) {
    setWriting(false);
    setAnswer(next);
    setAnnouncement(
      t("ui.agents.agentDecision.answered", {
        custom: next.custom ? "yes" : "no",
        name: `\u2068${name}\u2069`,
        answer: `\u2068${next.text}\u2069`,
      }),
    );
    timer.current = window.setTimeout(() => {
      const undo = undoButton.current;
      setExpired(true);
      setAnnouncement(
        t("ui.agents.agentDecision.working", { name: `\u2068${name}\u2069` }),
      );
      onComplete(
        decision.id,
        undo !== null && undo === undo.ownerDocument.activeElement,
      );
      decision.onAnswer(next);
    }, undoWindow);
  }

  function undo() {
    window.clearTimeout(timer.current);
    restoreFocus.current = decision.options.some(({ disabled }) => !disabled)
      ? "first"
      : "custom";
    setAnswer(undefined);
    setAnnouncement(t("ui.agents.agentDecision.undone"));
  }

  const firstEnabled = decision.options.findIndex(({ disabled }) => !disabled);
  return (
    <>
      <span className={styles.announcement} role="status">
        {announcement}
      </span>
      <div
        className={styles.decision}
        data-expired={expired || undefined}
        inert={expired || undefined}
        aria-hidden={expired || undefined}
      >
        <div className={styles.decisionInner}>
          {answer ? (
            <div className={styles.receipt}>
              <span className={styles.check}>
                <Icon icon={Check} className={styles.smallIcon} />
              </span>
              <span>
                {t.rich("ui.agents.agentDecision.answerReceipt", {
                  custom: answer.custom ? "yes" : "no",
                  agent: name,
                  text: answer.text,
                  name: (chunks) => <bdi>{chunks}</bdi>,
                  answer: (chunks) => (
                    <strong>
                      <bdi>{chunks}</bdi>
                    </strong>
                  ),
                })}
              </span>
              <Button
                className={styles.undo}
                variant="ghost"
                ref={undoButton}
                onClick={undo}
              >
                {t("ui.agents.agentDecision.undo")}
              </Button>
              <span className={styles.timer} aria-hidden="true">
                <span />
              </span>
            </div>
          ) : (
            <div className={styles.decisionBody}>
              <div
                className={styles.actions}
                role="group"
                aria-labelledby={questionId}
              >
                {writing ? (
                  <form
                    noValidate
                    className={styles.custom}
                    onSubmit={(event) => {
                      event.preventDefault();
                      const text = input.current?.value.trim();
                      if (text) record({ text, custom: true });
                      else input.current?.focus();
                    }}
                    onKeyDown={(event) => {
                      if (
                        event.key !== "Escape" ||
                        event.nativeEvent.isComposing
                      )
                        return;
                      event.stopPropagation();
                      restoreFocus.current = "custom";
                      setWriting(false);
                    }}
                  >
                    <Input
                      dir="auto"
                      ref={input}
                      autoComplete="off"
                      aria-label={t("ui.agents.agentDecision.tell", {
                        name: `\u2068${name}\u2069`,
                      })}
                      placeholder={t("ui.agents.agentDecision.tell", {
                        name: `\u2068${name}\u2069`,
                      })}
                    />
                    <Button type="submit" variant="primary">
                      {t("ui.agents.agentDecision.send")}
                    </Button>
                  </form>
                ) : (
                  <>
                    {decision.options.map(({ label, disabled }, index) => (
                      <Button
                        key={label}
                        className={styles.action}
                        variant={index === 0 ? "primary" : "secondary"}
                        disabled={disabled}
                        ref={index === firstEnabled ? firstAnswer : undefined}
                        onClick={() => {
                          record({ text: label, custom: false });
                        }}
                      >
                        {label}
                      </Button>
                    ))}
                    {decision.allowCustom && (
                      <Button
                        ref={customButton}
                        className={styles.customAction}
                        variant="ghost"
                        onClick={() => {
                          setWriting(true);
                        }}
                      >
                        {t("ui.agents.agentDecision.writeMyOwnAnswer")}
                      </Button>
                    )}
                  </>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </>
  );
}

export function AgentDecision({
  name,
  decision,
  questionId,
  onComplete,
}: {
  name: string;
  decision: AgentRowDecision;
  questionId: string;
  onComplete: (id: string, restoreFocus: boolean) => void;
}) {
  switch (decision.kind) {
    case "ask":
      return (
        <DecisionAsk
          key={decision.id}
          {...{ name, decision, questionId, onComplete }}
        />
      );
    case "copy":
      return <DecisionCopy decision={decision} />;
    case "quote":
      return (
        <div className={styles.decisionBody}>
          <p className={styles.checkpoint}>
            <q>{decision.quote}</q>
            {decision.age && (
              <span className={styles.quoteAge}>{decision.age}</span>
            )}
          </p>
        </div>
      );
  }
}
