"use client";

import {
  Check,
  ChevronDown,
  House,
  Inbox,
  Layers,
  Newspaper,
  Search,
  UserRound,
} from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type SubmitEvent,
} from "react";
import { Icon } from "../../icon";
import { Badge } from "../badge";
import { Card } from "../card";
import { Textarea } from "../textarea";
import { MarkdownToolbar, ToolbarView, type ToolbarMode } from "../toolbar";
import { ToolbarPreview } from "../toolbar/toolbar-preview.story-fixture";
import { Tray, TrayHeader } from "../tray";
import { VisuallyHidden } from "../visually-hidden";
import { Button } from "./button";
import styles from "./button-stories.module.css";

const tabs = [
  { label: "Home", icon: House },
  { label: "Inbox", icon: Inbox },
  { label: "Feed", icon: Newspaper },
  { label: "Spaces", icon: Layers },
  { label: "Me", icon: UserRound },
];
const undoDurationMs = 10_000;

export function PhoneRequestStory({ request }: { request?: ReactNode }) {
  const [showAnswer, setShowAnswer] = useState(false);
  const [answer, setAnswer] = useState("");
  const [mode, setMode] = useState<ToolbarMode>("write");
  const [previewHeight, setPreviewHeight] = useState<number>();
  const [reply, setReply] = useState("");
  const [canUndo, setCanUndo] = useState(false);
  const timer = useRef<number | undefined>(undefined);
  const priorFocus = useRef<HTMLElement | null>(null);
  const writeField = useRef<HTMLTextAreaElement>(null);
  const undoAction = useRef<HTMLButtonElement>(null);
  const result = useRef<HTMLDivElement>(null);
  const requestTitle = useId();
  const answerForm = useId();
  const editorId = useId();
  const previewId = useId();
  const preview = mode === "preview";

  useEffect(
    () => () => {
      window.clearTimeout(timer.current);
    },
    [],
  );

  function hold(label: string, origin: HTMLElement | null) {
    priorFocus.current = origin;
    setReply(label);
    setCanUndo(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => {
      if (document.activeElement === undoAction.current)
        result.current?.focus();
      setCanUndo(false);
    }, undoDurationMs);
  }

  function undo() {
    window.clearTimeout(timer.current);
    setReply("");
    setCanUndo(false);
    window.requestAnimationFrame(() =>
      priorFocus.current?.focus({ preventScroll: true }),
    );
  }

  function toggleAnswer() {
    if (!showAnswer) setMode("write");
    setShowAnswer(!showAnswer);
  }

  useLayoutEffect(() => {
    if (showAnswer && mode === "write") {
      writeField.current?.focus({ preventScroll: true });
    }
  }, [showAnswer, mode]);

  function changeMode(next: ToolbarMode) {
    if (next === "preview" && mode !== "preview") {
      setPreviewHeight(writeField.current?.offsetHeight);
    }
    setMode(next);
  }

  function sendAnswer(event: SubmitEvent<HTMLFormElement>) {
    event.preventDefault();
    const text = answer.trim();
    if (text) {
      const origin = preview ? event.nativeEvent.submitter : writeField.current;
      hold(`“${text}”`, origin instanceof HTMLElement ? origin : null);
    } else if (preview) {
      changeMode("write");
    } else {
      writeField.current?.focus();
    }
  }

  useEffect(() => {
    if (canUndo) undoAction.current?.focus({ preventScroll: true });
  }, [canUndo]);

  return (
    <div className={request ? undefined : styles.phone}>
      {!request && (
        <div className={styles.phoneHeader} aria-hidden="true">
          <span className={styles.orgInitial}>A</span>
          <strong>
            Rowanfield <Icon icon={ChevronDown} />
          </strong>
          <span className={styles.phoneSearch}>
            <Icon icon={Search} size="md" />
          </span>
        </div>
      )}
      <div className={request ? undefined : styles.phoneBody}>
        <Tray aria-labelledby={requestTitle}>
          <TrayHeader
            icon={Inbox}
            heading={<h2 id={requestTitle}>Waiting on you</h2>}
          />
          <Card className={styles.request}>
            {request ?? (
              <div className={styles.requestInfo}>
                <span className={styles.agentInitial} aria-hidden="true">
                  H
                </span>
                <div>
                  <p className={styles.requestMeta}>
                    <strong>Harbor</strong> asks you · Customer research ·{" "}
                    <span className={styles.requestAge}>1d</span>
                  </p>
                  <p className={styles.requestQuestion}>
                    Refund order #4821 in full?
                  </p>
                </div>
                <span className={styles.requestAmount}>$640</span>
              </div>
            )}
            <div className={styles.requestActions} hidden={Boolean(reply)}>
              <Button
                variant="primary"
                size="touch"
                onClick={(event) => {
                  hold("Refund $640", event.currentTarget);
                }}
              >
                Refund $640
              </Button>
              <Button
                size="touch"
                onClick={(event) => {
                  hold("Refund $320", event.currentTarget);
                }}
              >
                Refund $320
              </Button>
              <Button
                variant="ghost"
                size="touch"
                className={styles.textAction}
                aria-expanded={showAnswer}
                aria-controls={answerForm}
                onClick={toggleAnswer}
              >
                Write my own answer
              </Button>
              <form
                className={styles.requestActions}
                id={answerForm}
                hidden={!showAnswer}
                onSubmit={sendAnswer}
              >
                <ToolbarView
                  controls={preview ? previewId : editorId}
                  mode={mode}
                  onModeChange={changeMode}
                />
                <MarkdownToolbar
                  aria-controls={editorId}
                  editorRef={writeField}
                  value={answer}
                  variant="phone"
                  mode={mode}
                />
                <Textarea
                  id={editorId}
                  ref={writeField}
                  rows={2}
                  value={answer}
                  onValueChange={setAnswer}
                  aria-label="Your answer to Harbor"
                  placeholder="Write your answer to Harbor"
                  hidden={preview}
                />
                {preview && (
                  <div
                    id={previewId}
                    className={styles.answerPreview}
                    style={{ minBlockSize: previewHeight }}
                  >
                    <ToolbarPreview markdown={answer} />
                  </div>
                )}
                <Button type="submit" variant="primary" size="touch">
                  Send
                </Button>
              </form>
            </div>
            <VisuallyHidden role="status">
              {reply ? `Answered ${reply}` : ""}
            </VisuallyHidden>
            <div
              className={styles.requestResult}
              ref={result}
              tabIndex={-1}
              hidden={!reply}
              data-undo-ended={!canUndo || undefined}
            >
              <span className={styles.resultIcon}>
                <Icon icon={Check} />
              </span>
              <p>
                <strong>Answered</strong> {reply}
              </p>
              <Button
                variant="ghost"
                size="touch"
                className={styles.textAction}
                ref={undoAction}
                onClick={undo}
              >
                Undo
              </Button>
              <span className={styles.undoTimer} aria-hidden="true">
                <span
                  style={{ animationDuration: `${String(undoDurationMs)}ms` }}
                />
              </span>
            </div>
          </Card>
        </Tray>
      </div>
      {!request && (
        <div className={styles.phoneTabs} aria-hidden="true">
          {tabs.map(({ label, icon }) => (
            <div key={label} data-current={label === "Home" || undefined}>
              <Icon icon={icon} size="md" />
              {label}
              {label === "Inbox" ? <Badge count={3} placement="phone" /> : null}
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
