"use client";

import { useTranslations } from "#translator";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import { type ProvenanceSegment } from "@lorebay/ui/provenance-line";
import {
  ChevronRight,
  FileText,
  ListTodo,
  type LucideIcon,
} from "lucide-react";
import { Fold } from "./checks-tab";
import css from "./goal-tabs.module.css";

type WorkItem = { title: string; line: string; href?: string };

export interface WorkTabProps {
  /** Link to the Tasks list filtered to this goal. */
  mapHref?: string;
  lanes: readonly {
    id: string;
    byline: readonly ProvenanceSegment[];
    liveHref?: string;
    tasks: readonly WorkItem[];
  }[];
  finished?: readonly WorkItem[];
  results?: readonly WorkItem[];
  questions?: readonly WorkItem[];
  summary?: readonly string[];
}

function WorkRow({
  title,
  line,
  href,
  icon,
}: Omit<WorkItem, "line"> & { line?: string; icon: LucideIcon }) {
  return (
    <li>
      <Link
        href={href}
        render={href ? undefined : <span />}
        className={css.workRow}
      >
        <span className={css.mark}>
          <Icon icon={icon} />
        </span>
        <span>
          <strong>{title}</strong>
          {line && <small>{line}</small>}
        </span>
        <Icon icon={ChevronRight} />
      </Link>
    </li>
  );
}

function WorkRows({
  items,
  result,
}: {
  items: readonly WorkItem[];
  result?: boolean;
}) {
  return (
    <ul className={css.rows}>
      {items.map((item) => (
        <WorkRow
          key={item.href ?? item.title}
          {...item}
          icon={result ? FileText : ListTodo}
        />
      ))}
    </ul>
  );
}

export function WorkTab({
  mapHref,
  finished,
  results,
  questions,
  summary,
}: WorkTabProps) {
  const t = useTranslations();
  const empty =
    !finished?.length &&
    !results?.length &&
    !questions?.length &&
    !summary?.length;
  return (
    <section className={css.tabBody} aria-label={t("web.goalPages.work.label")}>
      {mapHref && (
        <ul className={css.rows}>
          <WorkRow
            href={mapHref}
            title={t("web.goalPages.page.openInTasks")}
            icon={ListTodo}
          />
        </ul>
      )}
      {!!summary?.length && <p className={css.empty}>{summary.join(" · ")}</p>}
      {!!questions?.length && <WorkRows items={questions} />}
      {empty && !mapHref && (
        <p className={css.empty}>{t("web.goalPages.work.empty")}</p>
      )}
      {!!finished?.length && (
        <Fold
          title={t("web.goalPages.work.finishedCount", {
            count: finished.length,
          })}
          done
        >
          <WorkRows items={finished} />
        </Fold>
      )}
      {!!results?.length && (
        <section>
          <h2 className={css.byline}>{t("web.goalPages.work.results")}</h2>
          <WorkRows items={results} result />
        </section>
      )}
    </section>
  );
}
