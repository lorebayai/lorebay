import { Check } from "lucide-react";
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Button } from "../button";
import { Field, FieldDescription, FieldError, FieldLabel } from "../field";
import { Kbd } from "../kbd";
import { VisuallyHidden } from "../visually-hidden";
import { Textarea } from "./textarea";
import styles from "./textarea-stories.module.css";

const reasonLimit = 200;
const holdMilliseconds = 10_000;
const foldMilliseconds = 260;

type ReasonExampleProps = {
  initialValue?: string;
  initialSent?: boolean;
  placeholder?: string;
  description?: string;
  confirmation?: ReactNode;
  phone?: boolean;
};

export function ReasonExample({
  initialValue = "",
  initialSent = false,
  placeholder = "Say what needs to change",
  description = "Your reason will be read before the next attempt.",
  confirmation = <p>Your reason was sent.</p>,
  phone = false,
}: ReasonExampleProps) {
  const [value, setValue] = useState(initialValue);
  const [sent, setSent] = useState(initialSent);
  const field = useRef<HTMLTextAreaElement>(null);
  const edit = useRef<HTMLButtonElement>(null);
  const focusPending = useRef(false);
  const countId = useId();
  const length = Array.from(value).length;
  const excess = length - reasonLimit;
  const over = excess > 0;
  const empty = !value.trim();
  // Unavailable Send stays focusable so activation can return focus to the field.
  const unavailable = empty || over;
  const showCount = length >= 160;
  const sendLabel = empty
    ? "Write a reason first"
    : over
      ? `Cut ${String(excess)} character${excess === 1 ? "" : "s"}`
      : "Send";

  useLayoutEffect(() => {
    if (!focusPending.current) return;
    (sent ? edit.current : field.current)?.focus({ preventScroll: true });
    focusPending.current = false;
  }, [sent]);

  if (sent) {
    return (
      <div className={styles.reasonSent}>
        {confirmation}
        <Button
          ref={edit}
          className={styles.textAction}
          size="sm"
          variant="ghost"
          onClick={() => {
            focusPending.current = true;
            setSent(false);
          }}
        >
          Edit
        </Button>
      </div>
    );
  }

  return (
    <form
      className={styles.reason}
      data-phone={phone || undefined}
      onSubmit={(event) => {
        event.preventDefault();
        if (unavailable) {
          field.current?.focus();
          return;
        }
        focusPending.current = true;
        setSent(true);
      }}
    >
      <Field invalid={over ? true : undefined}>
        <FieldLabel>Why you declined</FieldLabel>
        <Textarea
          ref={field}
          className={styles.reasonTextarea}
          placeholder={placeholder}
          value={value}
          onValueChange={setValue}
          aria-describedby={showCount ? countId : undefined}
        />
        <div className={styles.reasonDetails}>
          {over ? (
            <FieldError match role="alert" className={styles.reasonError}>
              Keep it under 200 characters.
            </FieldError>
          ) : (
            <FieldDescription>{description}</FieldDescription>
          )}
          {showCount && (
            <span
              className={styles.count}
              data-level={over ? "over" : length >= 180 ? "warning" : undefined}
              id={countId}
            >
              {length} / {reasonLimit}
            </span>
          )}
        </div>
      </Field>
      <Button
        variant="primary"
        size={phone ? "touch" : "md"}
        type="submit"
        aria-disabled={unavailable || undefined}
        data-disabled={unavailable || undefined}
      >
        {sendLabel}
      </Button>
    </form>
  );
}

type ReasonSamplesProps = {
  disabledPlaceholder?: string;
  disabledDescription?: string;
  readOnlyDescription?: string;
};

export function ReasonSamples({
  disabledPlaceholder = "Say what needs to change",
  disabledDescription = "This request was withdrawn.",
  readOnlyDescription = "Sent with your decision",
}: ReasonSamplesProps) {
  return (
    <div className={styles.reasonSamples}>
      <section>
        <h3 className={styles.caption}>Disabled: nothing to answer</h3>
        <Field disabled className={styles.sample}>
          <FieldLabel>Why you declined</FieldLabel>
          <Textarea rows={2} maxRows={2} placeholder={disabledPlaceholder} />
          <FieldDescription>{disabledDescription}</FieldDescription>
        </Field>
      </section>
      <section>
        <h3 className={styles.caption}>Read-only: what you sent</h3>
        <Field className={styles.sample}>
          <FieldLabel>Your reason</FieldLabel>
          <Textarea
            readOnly
            rows={2}
            maxRows={2}
            defaultValue="The amount doesn't match the October order."
          />
          <FieldDescription>{readOnlyDescription}</FieldDescription>
        </Field>
      </section>
    </div>
  );
}

type AnswerExampleSlots = {
  editor: ReactNode;
  result: ReactNode;
  held: boolean;
  collapsed: boolean;
};

type AnswerExampleProps = {
  label?: string;
  placeholder?: string;
  context?: string;
  initialAnswer?: string;
  initialValue?: string;
  children?: (slots: AnswerExampleSlots) => ReactNode;
};

export function AnswerExample({
  label = "Your answer",
  placeholder = "Write your answer",
  context,
  initialAnswer,
  initialValue = "",
  children,
}: AnswerExampleProps) {
  const [draft, setDraft] = useState(initialValue);
  const [answer, setAnswer] = useState(initialAnswer);
  const [phase, setPhase] = useState<"edit" | "held" | "fold" | "clear">(
    initialAnswer ? "held" : "edit",
  );
  const field = useRef<HTMLTextAreaElement>(null);
  const undo = useRef<HTMLButtonElement>(null);
  const clear = useRef<HTMLParagraphElement>(null);
  const focusPending = useRef(false);
  const keysId = useId();
  const empty = !draft.trim();

  useEffect(() => {
    if (phase === "held") {
      const timeout = window.setTimeout(() => {
        focusPending.current =
          undo.current != null &&
          undo.current === undo.current.ownerDocument.activeElement;
        setPhase("fold");
      }, holdMilliseconds);
      return () => {
        window.clearTimeout(timeout);
      };
    }
    if (phase === "fold") {
      const timeout = window.setTimeout(() => {
        setPhase("clear");
      }, foldMilliseconds);
      return () => {
        window.clearTimeout(timeout);
      };
    }
  }, [phase]);

  useLayoutEffect(() => {
    if (!focusPending.current || phase === "fold") return;
    focusPending.current = false;
    if (phase === "edit") {
      const textarea = field.current;
      textarea?.focus({ preventScroll: true });
      textarea?.setSelectionRange(textarea.value.length, textarea.value.length);
    } else if (phase === "held") {
      undo.current?.focus({ preventScroll: true });
    } else {
      const status = clear.current;
      if (!status) return;
      const document = status.ownerDocument;
      if (document.hasFocus() && document.activeElement === document.body) {
        status.focus({ preventScroll: true });
      }
    }
  }, [phase]);

  function send(value: string) {
    const text = value.trim();
    if (!text) {
      field.current?.focus();
      return;
    }
    focusPending.current = true;
    setAnswer(text);
    setPhase("held");
  }

  if (phase === "clear") {
    return (
      <p ref={clear} className={styles.clear} role="status" tabIndex={-1}>
        <Icon icon={Check} />
        <span>
          <b>All clear.</b> Nothing waits on you here.
        </span>
      </p>
    );
  }

  const editor = (
    <form
      className={styles.answer}
      onSubmit={(event) => {
        event.preventDefault();
        send(draft);
      }}
    >
      {context && <p className={styles.answerContext}>{context}</p>}
      <Textarea
        ref={field}
        rows={1}
        maxRows={5}
        aria-label={label}
        aria-describedby={keysId}
        placeholder={placeholder}
        value={draft}
        onValueChange={setDraft}
        enterKeyHint="send"
        onKeyDown={(event) => {
          // eslint-disable-next-line @typescript-eslint/no-deprecated -- Safari can finish composition before its Enter event.
          const imeKey = event.nativeEvent.keyCode === 229;
          if (
            event.defaultPrevented ||
            event.key !== "Enter" ||
            event.shiftKey ||
            event.altKey ||
            event.ctrlKey ||
            event.metaKey ||
            event.nativeEvent.isComposing ||
            imeKey
          ) {
            return;
          }
          event.preventDefault();
          send(event.currentTarget.value);
        }}
      />
      <div className={styles.answerFooter}>
        <p className={styles.keys} id={keysId}>
          <span className={styles.keysUnit}>
            <Kbd label="Enter">↵</Kbd> sends
          </span>
          <span aria-hidden="true">·</span>
          <span className={styles.keysUnit}>
            <Kbd>Shift</Kbd> <Kbd label="Enter">↵</Kbd> new line
          </span>
        </p>
        <Button
          size="sm"
          variant="primary"
          type="submit"
          aria-disabled={empty || undefined}
          data-disabled={empty || undefined}
        >
          Send
        </Button>
      </div>
    </form>
  );
  const result = (
    <div className={styles.held}>
      <span className={styles.check}>
        <Icon icon={Check} />
      </span>
      <p role="status">
        <span className={styles.heldText}>You answered: “{answer}”</span>
        <VisuallyHidden>. Undo for 10 seconds.</VisuallyHidden>
      </p>
      <Button
        ref={undo}
        className={styles.textAction}
        size="sm"
        variant="ghost"
        onClick={() => {
          focusPending.current = true;
          setDraft(answer ?? "");
          setPhase("edit");
        }}
      >
        Undo
      </Button>
      <span aria-hidden="true" className={styles.timer}>
        <span />
      </span>
    </div>
  );
  const collapsed = phase === "fold";
  const held = phase !== "edit";
  return children ? (
    children({ editor, result, held, collapsed })
  ) : (
    <div
      className={styles.standInAnswer}
      data-collapsed={collapsed || undefined}
      inert={collapsed || undefined}
    >
      <div>{held ? result : editor}</div>
    </div>
  );
}
