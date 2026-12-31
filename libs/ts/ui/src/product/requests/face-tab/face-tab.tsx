"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Check } from "lucide-react";
import {
  Component,
  createRef,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import { Icon } from "../../../icon";
import { Card } from "../../../primitives/card";
import { partClassName } from "../../../styles/part-class-name";
import { StatusLabel } from "../../shared/status-label";
import { AnswerOptions, type AnswerOptionsProps } from "../answer-options";
import styles from "./face-tab.module.css";

export type FaceTabRecipient = {
  state: "waiting" | "handed";
  who: string;
  /** Set when the host identifies the recipient as the current viewer. */
  forViewer?: boolean;
};

export type FaceTabProps = Omit<PartProps<"span">, "children"> &
  FaceTabRecipient &
  (
    | {
        variant?: "tab";
        age: string;
        /** Use the shorter hanging tab on a status-column card. */
        size?: "default" | "compact";
      }
    | { variant: "chip"; age?: never; size?: never }
  );

export function FaceTab({
  state,
  who,
  forViewer = false,
  variant = "tab",
  size,
  age,
  className,
  render,
  ...props
}: FaceTabProps) {
  const label = (
    <StatusLabel
      object="request"
      state={state}
      who={who}
      viewer={forViewer ? who.trim() : undefined}
      className={styles.status}
    />
  );

  return renderElement(
    "span",
    mergeProps(
      {
        className: partClassName(styles.tab, className),
        "data-variant": variant,
        "data-size": variant === "tab" ? (size ?? "default") : undefined,
        "data-for-viewer": forViewer || undefined,
        children: (
          <>
            {label}
            {age !== undefined && <span className={styles.age}>{age}</span>}
          </>
        ),
      },
      props,
    ),
    render,
  );
}

export type FaceTabAnswer = {
  by: string;
  choice: string;
  /** Display time such as `"10:24 AM"`. */
  time: string;
  /** Machine-readable time for `<time dateTime>`, such as `"10:24"`. */
  dateTime: string;
};

export type FaceTabQuestion = Pick<
  AnswerOptionsProps,
  "options" | "disabled" | "labels"
> & {
  prompt: string;
  onPick: NonNullable<AnswerOptionsProps["onPick"]>;
};

export type FaceTabTaskProps = Omit<PartProps<"div">, "children"> & {
  recipient: FaceTabRecipient & { age: string };
  taskKey: string;
  title: string;
  progress: string;
  agent?: ReactNode;
  question?: FaceTabQuestion;
  /** A recorded web answer folds the tab and question, even if the host clears the question. */
  answer?: FaceTabAnswer;
  /** The recorded answer's line before its time. */
  answerLabel?: (answer: FaceTabAnswer) => string;
};

type QuestionFoldProps = {
  answered: boolean;
  question?: FaceTabQuestion;
  result: RefObject<HTMLDivElement | null>;
};

type QuestionFoldState = {
  question?: FaceTabQuestion;
  answered: boolean;
  answerOptionsKey: number;
};

class QuestionFold extends Component<QuestionFoldProps, QuestionFoldState> {
  state: QuestionFoldState = {
    question: this.props.question,
    answered: this.props.answered,
    answerOptionsKey: 0,
  };
  private body = createRef<HTMLDivElement>();

  static getDerivedStateFromProps(
    { answered, question }: QuestionFoldProps,
    previous: QuestionFoldState,
  ): Partial<QuestionFoldState> | null {
    if (answered) return previous.answered ? null : { answered };
    if (!previous.answered && question === previous.question) return null;
    return {
      answered,
      question,
      answerOptionsKey: previous.answerOptionsKey + Number(previous.answered),
    };
  }

  getSnapshotBeforeUpdate(previous: QuestionFoldProps): boolean {
    const body = this.body.current;
    // AnswerOptions can remove a focused editor during the same commit.
    return (
      !previous.answered &&
      this.props.answered &&
      body !== null &&
      body.contains(body.ownerDocument.activeElement)
    );
  }

  componentDidUpdate(
    _previousProps: QuestionFoldProps,
    _previousState: QuestionFoldState,
    ownedFocus: boolean,
  ) {
    const body = this.body.current;
    if (!ownedFocus || !body) return;

    const { activeElement, body: documentBody } = body.ownerDocument;
    if (activeElement === documentBody || body.contains(activeElement)) {
      this.props.result.current?.focus({ preventScroll: true });
    }
  }

  render() {
    const { answered } = this.props;
    const { question, answerOptionsKey } = this.state;
    if (!question) return null;

    return (
      <div
        className={styles.fold}
        data-closed={answered || undefined}
        inert={answered}
      >
        <div className={styles.foldContent}>
          <div className={styles.question} ref={this.body}>
            <p>{question.prompt}</p>
            <AnswerOptions
              key={answerOptionsKey}
              options={question.options}
              disabled={question.disabled}
              labels={question.labels}
              onPick={question.onPick}
            />
          </div>
        </div>
      </div>
    );
  }
}

export function FaceTabTask({
  recipient,
  taskKey,
  title,
  progress,
  agent,
  question,
  answer,
  answerLabel,
  className,
  render,
  ...props
}: FaceTabTaskProps) {
  const t = useTranslations();
  const formatAnswerLabel =
    answerLabel ??
    (({ by, choice }: FaceTabAnswer) =>
      t("ui.compositions.faceTab.answeredOnWeb", { by, choice }));
  const answered = answer !== undefined;
  const [settling, setSettling] = useState(false);
  const wasAnswered = useRef(answered);
  const result = useRef<HTMLDivElement>(null);

  useLayoutEffect(() => {
    if (wasAnswered.current === answered) return;

    wasAnswered.current = answered;
    setSettling(answered);
  }, [answered]);

  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.task, className),
        "data-state": answered ? "answered" : recipient.state,
        children: (
          <>
            <div
              className={styles.fold}
              data-closed={answered || undefined}
              inert={answered}
            >
              <div className={styles.foldContent}>
                <div className={styles.tabInset}>
                  <FaceTab {...recipient} />
                </div>
              </div>
            </div>
            <Card className={styles.card}>
              <div className={styles.header}>
                {agent}
                <div className={styles.detail}>
                  <div className={styles.title}>
                    <span className={styles.key}>{taskKey}</span> {title}
                  </div>
                  <div className={styles.progress}>{progress}</div>
                </div>
              </div>
              <QuestionFold
                answered={answered}
                question={question}
                result={result}
              />
              <div
                className={styles.fold}
                data-closed={!answered || undefined}
                inert={!answered}
              >
                <div className={styles.foldContent}>
                  <div
                    ref={result}
                    className={styles.result}
                    data-settling={settling || undefined}
                    tabIndex={-1}
                    role="status"
                  >
                    {answer && (
                      <>
                        <span className={styles.check}>
                          <Icon icon={Check} className={styles.checkIcon} />
                        </span>
                        <span className={styles.resultText}>
                          {formatAnswerLabel(answer)}{" "}
                          <time
                            className={styles.time}
                            dateTime={answer.dateTime}
                          >
                            {answer.time}
                          </time>
                        </span>
                      </>
                    )}
                  </div>
                </div>
              </div>
            </Card>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
