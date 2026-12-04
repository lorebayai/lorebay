"use client";

import { useLayoutEffect, useRef, useState } from "react";
import { Button } from "../../../primitives/button";
import { Input } from "../../../primitives/input";
import { cx } from "../../../styles/cx";
import { RequestRowHeld } from "../../requests/request-row";
import type { WaitingOnYouAnswer } from "./waiting-on-you";
import styles from "./waiting-on-you.module.css";

export const holdMilliseconds = 10_000;

type Option = { id: string; label: string };
type OptionAnswer = Extract<WaitingOnYouAnswer, { kind: "option" }>;

export type AnswerChoice =
  | Omit<OptionAnswer, "requestId">
  | Omit<Extract<WaitingOnYouAnswer, { kind: "custom" }>, "requestId">;

export type Held = {
  answer: OptionAnswer;
  until: number;
};

export function holdAnswer(answer: OptionAnswer): Held {
  return { answer, until: Date.now() + holdMilliseconds };
}

export function useAnswerHold<Answer extends { requestId: string }>(
  onAnswer: ((answer: Answer) => void) | undefined,
) {
  const pending = useRef(
    new Map<
      string,
      {
        timer: ReturnType<typeof setTimeout>;
        commit: () => void;
      }
    >(),
  );

  useLayoutEffect(() => {
    const answers = pending.current;
    return () => {
      // Remove every pending answer before a host callback can reenter cleanup.
      const outstanding = Array.from(answers.values());
      answers.clear();
      for (const { timer } of outstanding) clearTimeout(timer);
      const errors: unknown[] = [];
      for (const { commit } of outstanding) {
        try {
          commit();
        } catch (error) {
          errors.push(error);
        }
      }
      if (errors.length === 1) throw errors[0];
      if (errors.length > 1)
        throw new AggregateError(
          errors,
          "Multiple accepted answers failed to deliver.",
        );
    };
  }, []);

  function hold(answer: Answer, onExpiry: () => void) {
    const acceptedBy = onAnswer;
    if (!acceptedBy || pending.current.has(answer.requestId)) return false;
    const commit = () => {
      acceptedBy(answer);
    };
    const timer = setTimeout(() => {
      if (pending.current.get(answer.requestId)?.timer !== timer) return;
      pending.current.delete(answer.requestId);
      onExpiry();
      commit();
    }, holdMilliseconds);
    pending.current.set(answer.requestId, { timer, commit });
    return true;
  }

  function cancel(requestId: string) {
    const answer = pending.current.get(requestId);
    if (!answer) return false;
    pending.current.delete(requestId);
    clearTimeout(answer.timer);
    return true;
  }

  return {
    hold,
    cancel,
    has: (requestId: string) => pending.current.has(requestId),
  };
}

export function QuestionActions({
  options,
  asker,
  disabled = false,
  onChoose,
}: {
  options: readonly Option[];
  asker?: string;
  /** Holds the choices while the question shows only its preview. */
  disabled?: boolean;
  onChoose: (choice: AnswerChoice, source: HTMLElement) => void;
}) {
  const [draft, setDraft] = useState<string>();
  const editor = useRef<HTMLInputElement>(null);
  const own = useRef<HTMLButtonElement>(null);
  const restoreOwn = useRef(false);

  const editing = draft !== undefined;
  useLayoutEffect(() => {
    if (editing) {
      if (editor.current !== editor.current?.ownerDocument.activeElement) {
        editor.current?.focus({ preventScroll: true });
      }
    } else if (restoreOwn.current) {
      restoreOwn.current = false;
      own.current?.focus({ preventScroll: true });
    }
  }, [editing]);

  if (draft !== undefined) {
    const label = asker ? `Your answer to ${asker}` : "Your answer";
    const text = draft.trim();
    return (
      <form
        className={styles.editor}
        onSubmit={(event) => {
          event.preventDefault();
          if (!text) return;
          onChoose({ kind: "custom", text }, event.currentTarget);
          setDraft(undefined);
        }}
      >
        <Input
          ref={editor}
          aria-label={label}
          placeholder={label}
          value={draft}
          onValueChange={setDraft}
          autoComplete="off"
          enterKeyHint="send"
          onKeyDown={(event) => {
            if (event.key === "Escape" && !event.nativeEvent.isComposing) {
              event.preventDefault();
              event.stopPropagation();
              restoreOwn.current = true;
              setDraft(undefined);
            }
          }}
        />
        <Button type="submit" variant="primary" disabled={!text}>
          Send
        </Button>
      </form>
    );
  }

  return (
    <div className={styles.choices}>
      {options.map(({ id, label }, index) => (
        <Button
          key={id}
          className={styles.choice}
          data-choice-id={id}
          variant={index === 0 ? "primary" : "secondary"}
          disabled={disabled}
          focusableWhenDisabled
          onClick={(event) => {
            onChoose(
              { kind: "option", optionId: id, text: label },
              event.currentTarget,
            );
          }}
        >
          {label}
        </Button>
      ))}
      <Button
        ref={own}
        className={cx(styles.textAction, styles.own)}
        data-own-answer=""
        variant="ghost"
        size="sm"
        disabled={disabled}
        focusableWhenDisabled
        onClick={() => {
          setDraft("");
        }}
      >
        Write my own answer
      </Button>
    </div>
  );
}

export function HeldAnswer({
  held,
  undo,
}: {
  held: Held;
  undo: (source: HTMLElement) => void;
}) {
  const { answer, until } = held;
  return (
    <RequestRowHeld
      data-undo-answer=""
      verb="Answered"
      detail={answer.text}
      until={until}
      onUndo={(event) => {
        undo(event.currentTarget);
      }}
    />
  );
}
