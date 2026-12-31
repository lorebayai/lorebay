import { useLocale, useTranslations } from "#translator";
import { Icon } from "@lorebay/ui/icon";
import {
  ProvenanceLine,
  type ProvenanceSegment,
} from "@lorebay/ui/provenance-line";
import { formats } from "@lorebay/ui/format";
import { Check, TriangleAlert, X } from "lucide-react";
import type { ReactNode } from "react";
import css from "./goal-tabs.module.css";

const bdi = (chunks: ReactNode) => <bdi>{chunks}</bdi>;

type Update = {
  date: string;
  title: string;
  text: string;
  health?: { label: string; tone: "positive" | "warning" | "danger" };
  reportedHealth?: string;
};

export interface UpdatesTabProps {
  byline?: readonly ProvenanceSegment[];
  current?: { title: string; age: string; ageText?: string };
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
  const t = useTranslations();
  const locale = useLocale();
  const nextText = next
    ? t("web.goalPages.updates.nextUpdate", {
        date: formats(locale, "UTC").monthDay(next),
      })
    : undefined;
  const healthMeta = [health?.label, reportedHealth, nextText]
    .filter((part): part is string => Boolean(part))
    .join(" · ");
  return (
    <li>
      <time dateTime={date}>{formats(locale, "UTC").monthDay(date)}</time>
      <div>
        <h2>{title}</h2>
        <p dir="auto">{text}</p>
        {healthMeta && (
          <p className={css.updateHealth} data-tone={health?.tone}>
            {health && <Icon icon={healthMarks[health.tone]} />}
            <span>{healthMeta}</span>
          </p>
        )}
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
  const t = useTranslations();
  const ordered = [...updates].sort(
    (a, b) => Date.parse(b.date) - Date.parse(a.date),
  );
  if (!ordered.length && !current)
    return <p className={css.empty}>{t("web.goalPages.updates.empty")}</p>;
  return (
    <section
      className={css.tabBody}
      aria-label={t("web.goalPages.updates.label")}
    >
      {byline && <ProvenanceLine segments={byline} />}
      <ol className={css.timeline}>
        {current && (
          <li>
            <strong>{t("web.goalPages.updates.now")}</strong>
            <div>
              <h2>{current.title}</h2>
              <p>
                {current.ageText ??
                  t.rich("web.goalPages.updates.ageAgo", {
                    age: current.age,
                    v: bdi,
                  })}
              </p>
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
