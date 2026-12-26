import { useTranslations } from "#translator";
import { Clock } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../../icon";
import { Card, type CardProps } from "../../../primitives/card";
import { cx } from "../../../styles/cx";
import { partClassName } from "../../../styles/part-class-name";
import { HarnessLogo } from "../../agents/harness-logo";
import { StatusLabel, type StatusState } from "../../shared/status-label";
import styles from "./update-card.module.css";

type GoalState = StatusState<"goal">;

export type UpdateDate = {
  dateTime: string;
  label: string;
};

export type UpdateRecord = {
  author: string;
  date: UpdateDate;
  reportedState: GoalState;
  text: string;
};

type GoalIdentity = { name: string; space?: string };

export type UpdateCardProps = Omit<CardProps, "children" | "size" | "variant"> &
  (
    | {
        variant?: "latest";
        goal: GoalIdentity;
        derivedState: GoalState;
        update: UpdateRecord & { age: string; harness?: string };
        nextDue: UpdateDate;
        reason?: string;
        /** Earlier updates, newest first. */
        history?: readonly UpdateRecord[];
        quote?: ReactNode;
        nowLine?: ReactNode;
      }
    | {
        variant: "missing";
        goal: GoalIdentity;
        derivedState: GoalState;
        due: UpdateDate;
        author: string;
      }
    | {
        variant: "new";
        goal: GoalIdentity;
        due: UpdateDate;
        author: string;
      }
    | {
        variant: "history";
        nextDue: UpdateDate;
        /** Recorded updates, newest first. */
        history: readonly UpdateRecord[];
      }
  );

function DateText({
  date,
  className,
}: {
  date: UpdateDate;
  className?: string;
}) {
  return (
    <time dateTime={date.dateTime} className={className}>
      {date.label}
    </time>
  );
}

function UpdateHistory({
  history,
  nextDue,
}: {
  history: readonly UpdateRecord[];
  nextDue?: UpdateDate;
}) {
  const t = useTranslations();
  return (
    <div className={styles.history}>
      {nextDue && (
        <div className={styles.record}>
          <DateText date={nextDue} className={styles.recordDate} />
          <span className={styles.dueLabel}>
            {t("ui.goalCards.updateCard.nextDue")}
          </span>
        </div>
      )}
      {history.length > 0 && (
        <ol
          aria-label={t("ui.goalCards.updateCard.historyLabel")}
          className={cx(styles.records, nextDue && styles.afterDue)}
          role="list"
        >
          {history.map(({ date, author, reportedState, text }, position) => (
            <li
              className={styles.record}
              key={`${date.dateTime}:${String(position)}`}
            >
              <DateText date={date} className={styles.recordDate} />
              <span className={styles.recordState}>
                <StatusLabel object="goal" state={reportedState} />
                <span className={styles.meta}>{author}</span>
              </span>
              <p className={styles.recordText}>{text}</p>
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}

function GoalName({ goal }: { goal: GoalIdentity }) {
  return (
    <div className={styles.goal}>
      <span className={styles.goalName}>{goal.name}</span>
      {goal.space && <span className={styles.meta}>{goal.space}</span>}
    </div>
  );
}

function UpdateAge({ update }: { update: UpdateRecord & { age: string } }) {
  return (
    <time
      className={styles.age}
      dateTime={update.date.dateTime}
      title={update.date.label}
    >
      {update.age}
    </time>
  );
}

export function UpdateCard(props: UpdateCardProps) {
  const t = useTranslations();
  if (props.variant === "history") {
    const { variant, className, nextDue, history, ...cardProps } = props;
    return (
      <Card
        {...cardProps}
        className={className}
        data-variant={variant}
        size="tight"
      >
        <UpdateHistory history={history} nextDue={nextDue} />
      </Card>
    );
  }

  if (props.variant === "new") {
    const { variant, className, goal, due, author, ...cardProps } = props;
    return (
      <Card
        {...cardProps}
        className={partClassName(styles.card, className)}
        data-variant={variant}
      >
        <GoalName goal={goal} />
        <div className={styles.slot}>
          <strong>{t("ui.goalCards.updateCard.noUpdateYet")}</strong>
          <p className={styles.slotDetail}>
            {t.rich("ui.goalCards.updateCard.firstUpdateDue", {
              author,
              date: () => <DateText date={due} className={styles.date} />,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </p>
        </div>
      </Card>
    );
  }

  if (props.variant === "missing") {
    const {
      variant,
      className,
      goal,
      derivedState,
      due,
      author,
      ...cardProps
    } = props;
    return (
      <Card
        {...cardProps}
        className={partClassName(styles.card, className)}
        data-variant={variant}
      >
        <GoalName goal={goal} />
        <div className={styles.header}>
          <StatusLabel object="goal" state={derivedState} />
        </div>
        <p className={styles.missing}>
          <Icon icon={Clock} className={styles.clock} />
          <span>
            {t.rich("ui.goalCards.updateCard.updateMissing", {
              author,
              date: () => <DateText date={due} />,
              strong: (chunks) => <strong>{chunks}</strong>,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </span>
        </p>
        <p className={styles.secondary}>
          {t("ui.goalCards.updateCard.checksAlone")}
        </p>
      </Card>
    );
  }

  const {
    variant = "latest",
    className,
    goal,
    derivedState,
    update,
    nextDue,
    reason,
    history,
    quote,
    nowLine,
    ...cardProps
  } = props;
  const reportedState =
    update.reportedState === "over-budget"
      ? "overBudget"
      : update.reportedState;
  const disagreement = derivedState !== update.reportedState;

  return (
    <Card
      {...cardProps}
      className={partClassName(styles.card, className)}
      data-variant={variant}
    >
      <GoalName goal={goal} />
      <div className={styles.header}>
        <StatusLabel object="goal" state={derivedState} />
        {disagreement ? (
          <span className={styles.report}>
            {t.rich("ui.goalCards.updateCard.authorSays", {
              author: update.author,
              state: reportedState,
              v: (chunks) => <bdi>{chunks}</bdi>,
              age: () => <UpdateAge update={update} />,
            })}
          </span>
        ) : (
          <>
            <span className={styles.author}>
              {update.author}
              {update.harness && (
                <HarnessLogo harness={update.harness} namedBy={update.author} />
              )}
            </span>
            <UpdateAge update={update} />
          </>
        )}
      </div>
      {quote ?? (
        <figure className={styles.quote}>
          <figcaption className={styles.meta}>
            {t.rich("ui.goalCards.updateCard.authorsUpdate", {
              author: update.author,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </figcaption>
          <blockquote className={styles.words}>
            {t.rich("ui.goalCards.updateCard.quote", {
              text: update.text,
              v: (chunks) => <bdi>{chunks}</bdi>,
            })}
          </blockquote>
        </figure>
      )}
      {reason && <p className={styles.secondary}>{reason}</p>}
      <p className={styles.next}>
        <Icon icon={Clock} className={styles.clock} />
        <span>
          {t.rich("ui.goalCards.updateCard.nextDueLine", {
            date: () => <DateText date={nextDue} className={styles.date} />,
          })}
        </span>
      </p>
      {history && history.length > 0 && (
        <div className={styles.previous}>
          <UpdateHistory history={history} />
        </div>
      )}
      {nowLine != null && <div className={styles.now}>{nowLine}</div>}
    </Card>
  );
}
