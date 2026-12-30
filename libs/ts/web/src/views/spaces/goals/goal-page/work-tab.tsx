"use client";

import { useTranslations } from "#translator";
import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import {
  ProvenanceLine,
  type ProvenanceSegment,
} from "@lorebay/ui/provenance-line";
import {
  ChevronRight,
  FileText,
  ListTodo,
  Network,
  type LucideIcon,
} from "lucide-react";
import { Fold } from "./checks-tab";
import css from "./goal-tabs.module.css";

type WorkItem = { title: string; line: string; href?: string };

export interface WorkTabProps {
  /** The goal-scoped Tasks map; set only where the map is released. */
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
  lanes,
  finished,
  results,
  questions,
  summary,
}: WorkTabProps) {
  const t = useTranslations();
  const active = lanes.filter(({ tasks }) => tasks.length);
  const idle = lanes.filter(({ tasks }) => !tasks.length);
  const empty =
    !lanes.length &&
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
            title={t("web.goalPages.work.mapTitle")}
            icon={Network}
          />
        </ul>
      )}
      {!!summary?.length && <p className={css.empty}>{summary.join(" · ")}</p>}
      {!!questions?.length && <WorkRows items={questions} />}
      {empty && <p className={css.empty}>{t("web.goalPages.work.empty")}</p>}
      {active.map(({ id, byline, liveHref, tasks }) => (
        <section key={id}>
          <h2 className={css.byline}>
            {liveHref ? (
              <Link
                href={liveHref}
                title={t("web.goalPages.page.openLiveView")}
              >
                <ProvenanceLine segments={byline} />
              </Link>
            ) : (
              <ProvenanceLine segments={byline} />
            )}
          </h2>
          <WorkRows items={tasks} />
        </section>
      ))}
      {!!idle.length && (
        <Fold
          title={t("web.goalPages.work.idleAgents", { count: idle.length })}
        >
          <ul className={css.idle}>
            {idle.map(({ id, byline }) => (
              <li key={id}>
                <ProvenanceLine segments={byline} />
              </li>
            ))}
          </ul>
        </Fold>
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
