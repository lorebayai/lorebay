import { Layers } from "lucide-react";
import { type ReactNode, useEffect, useState } from "react";
import { Card } from "../card";
import { Tray, TrayHeader } from "../tray";
import { RelativeTime } from "./relative-time";
import styles from "./relative-time-stories.module.css";

export const storyTime = Date.UTC(2026, 10, 21, 10, 24);
export const olderTime = Date.UTC(2025, 11, 3, 16, 5);
export const disconnectTime = Date.UTC(2026, 11, 11, 10, 24);

export function minutesAgo(minutes: number) {
  return storyTime - minutes * 60_000;
}

function useStoryTime() {
  const [now, setNow] = useState(storyTime);
  useEffect(() => {
    const started = Date.now();
    const timer = setInterval(() => {
      setNow(storyTime + Math.floor((Date.now() - started) / 60_000) * 60_000);
    }, 60_000);
    return () => {
      clearInterval(timer);
    };
  }, []);
  return now;
}

export type TimedRow = {
  id: string;
  title: string;
  subtitle: string;
  leading: ReactNode;
  timestamp: number;
  showTimestamp?: boolean;
};

export function TimeRows({
  heading,
  rows,
  phone = false,
}: {
  heading?: string;
  rows: readonly TimedRow[];
  phone?: boolean;
}) {
  const now = useStoryTime();
  const card = (
    <Card size="tight" className={styles.rowsCard}>
      <ul className={styles.rows}>
        {rows.map((row) => (
          <li key={row.id}>
            {row.leading}
            <span className={styles.rowText}>
              <b>
                <span className={styles.identifier}>{row.id}</span>
                <bdi>{row.title}</bdi>
              </b>
              <small>{row.subtitle}</small>
            </span>
            <RelativeTime
              dateTime={row.timestamp}
              now={now}
              timeZone="UTC"
              size={phone ? "phone" : undefined}
              defaultTooltipOpen={row.showTimestamp}
            />
          </li>
        ))}
      </ul>
    </Card>
  );

  return (
    <div className={styles.stage} data-layout={phone ? "phone" : undefined}>
      {heading ? (
        <Tray>
          <TrayHeader icon={Layers} heading={<h2>{heading}</h2>} />
          {card}
        </Tray>
      ) : (
        card
      )}
    </div>
  );
}

export type TimelineSection = {
  title: string;
  events: readonly {
    timestamp: number;
    leading: ReactNode;
    content: ReactNode;
    subtitle: string;
  }[];
};

export function Timeline({
  sections,
}: {
  sections: readonly TimelineSection[];
}) {
  return (
    <div className={styles.stage}>
      <Card size="tight" className={styles.feed}>
        {sections.map((section) => (
          <section key={section.title}>
            <h2>{section.title}</h2>
            {section.events.map((event) => (
              <div key={event.timestamp} className={styles.event}>
                <RelativeTime
                  dateTime={event.timestamp}
                  now={storyTime}
                  timeZone="UTC"
                  variant="graded"
                />
                {event.leading}
                <p>
                  {event.content}
                  <small>{event.subtitle}</small>
                </p>
              </div>
            ))}
          </section>
        ))}
      </Card>
    </div>
  );
}

export function TimeSentences({
  rows,
  note,
}: {
  rows: readonly {
    key: string;
    heading: ReactNode;
    leading: ReactNode;
    sentence: ReactNode;
  }[];
  note: string;
}) {
  return (
    <div className={styles.stage}>
      <Card size="tight" className={styles.rowsCard}>
        <ul className={styles.rows}>
          {rows.map(({ key, heading, leading, sentence }) => (
            <li key={key}>
              {leading}
              <span className={styles.rowText}>
                <b>{heading}</b>
                <small>{sentence}</small>
              </span>
            </li>
          ))}
        </ul>
      </Card>
      <p className={styles.note}>{note}</p>
    </div>
  );
}
