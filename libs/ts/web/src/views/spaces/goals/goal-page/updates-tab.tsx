import { useLocale } from "#translator";
import { Icon } from "@lorebay/ui/icon";
import {
  ProvenanceLine,
  type ProvenanceSegment,
} from "@lorebay/ui/provenance-line";
import { formats } from "@lorebay/ui/format";
import { Check, TriangleAlert, X } from "lucide-react";
import css from "./goal-tabs.module.css";

type Update = {
  date: string;
  title: string;
  text: string;
  health: { label: string; tone: "positive" | "warning" | "danger" };
  reportedHealth?: string;
};

export interface UpdatesTabProps {
  byline?: readonly ProvenanceSegment[];
  current?: { title: string; age: string };
  updates: readonly Update[];
  next?: string;
}

export const healthMarks = {
  positive: Check,
  warning: TriangleAlert,
  danger: X,
};

function UpdateRow({
  date,
  title,
  text,
  health,
  reportedHealth,
  next,
}: Update & { next?: string }) {
  const locale = useLocale();
  return (
    <li>
      <time dateTime={date}>{formats(locale, "UTC").monthDay(date)}</time>
      <div>
        <h2>{title}</h2>
        <p dir="auto">{text}</p>
        <p className={css.updateHealth} data-tone={health.tone}>
          <Icon icon={healthMarks[health.tone]} />
          <span>
            {health.label}
            {reportedHealth && ` · ${reportedHealth}`}
            {next && ` · Next update ${formats(locale, "UTC").monthDay(next)}`}
          </span>
        </p>
      </div>
    </li>
  );
}

export function UpdatesTab({
  byline,
  current,
  updates,
  next,
}: UpdatesTabProps) {
  const ordered = [...updates].sort(
    (a, b) => Date.parse(b.date) - Date.parse(a.date),
  );
  if (!ordered.length && !current)
    return <p className={css.empty}>No updates yet.</p>;
  return (
    <section className={css.tabBody} aria-label="Updates">
      {byline && <ProvenanceLine segments={byline} />}
      <ol className={css.timeline}>
        {current && (
          <li>
            <strong>Now</strong>
            <div>
              <h2>{current.title}</h2>
              <p>{current.age} ago</p>
            </div>
          </li>
        )}
        {ordered.map((update, index) => (
          <UpdateRow
            key={update.date}
            {...update}
            next={index === 0 ? next : undefined}
          />
        ))}
      </ol>
    </section>
  );
}
