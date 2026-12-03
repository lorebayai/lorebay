import type { ReactNode } from "react";
import { cx } from "../../../styles/cx";
import styles from "./provenance-line.module.css";

export type ProvenanceHistoryEvent = {
  id: string;
  date: string;
  dateTime?: string;
  actor: ReactNode;
  action: string;
  channel: string;
};

export type ProvenanceHistoryProps = {
  record: ReactNode;
  events: readonly ProvenanceHistoryEvent[];
  className?: string;
};

export function ProvenanceHistory({
  record,
  events,
  className,
}: ProvenanceHistoryProps) {
  return (
    <div className={cx(styles.history, className)}>
      <div className={styles.record}>{record}</div>
      <ol className={styles.events} role="list">
        {events.map(({ id, date, dateTime, actor, action, channel }) => (
          <li className={styles.event} key={id}>
            {dateTime ? (
              <time dateTime={dateTime} className={styles.date}>
                {date}
              </time>
            ) : (
              <span className={styles.date}>{date}</span>
            )}
            <div className={styles.eventBody}>
              <div>
                {actor} {action}
              </div>
              <span className={styles.channel}>{channel}</span>
            </div>
          </li>
        ))}
      </ol>
    </div>
  );
}
