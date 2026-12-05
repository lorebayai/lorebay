"use client";

import { Icon } from "@lorebay/ui/icon";
import { Link } from "@lorebay/ui/link";
import {
  ProvenanceLine,
  type ProvenanceSegment,
} from "@lorebay/ui/provenance-line";
import { ChevronRight, FileText, ListTodo } from "lucide-react";
import { Fold } from "./checks-tab";
import css from "./goal-tabs.module.css";

type WorkItem = { title: string; line: string; href?: string };

export interface WorkTabProps {
  lanes: readonly {
    id: string;
    byline: readonly ProvenanceSegment[];
    liveHref?: string;
    tasks: readonly WorkItem[];
  }[];
  finished?: readonly WorkItem[];
  results?: readonly WorkItem[];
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
        <li key={item.href ?? item.title} className={css.item}>
          <Link
            href={item.href}
            render={item.href ? undefined : <span />}
            className={css.workRow}
          >
            <span className={css.mark}>
              <Icon icon={result ? FileText : ListTodo} />
            </span>
            <span>
              <strong>{item.title}</strong>
              <small>{item.line}</small>
            </span>
            <Icon icon={ChevronRight} />
          </Link>
        </li>
      ))}
    </ul>
  );
}

export function WorkTab({ lanes, finished, results }: WorkTabProps) {
  const active = lanes.filter(({ tasks }) => tasks.length);
  const idle = lanes.filter(({ tasks }) => !tasks.length);
  if (!lanes.length && !finished?.length && !results?.length)
    return <p className={css.empty}>No work yet.</p>;
  return (
    <section className={css.tabBody} aria-label="Work">
      {active.map(({ id, byline, liveHref, tasks }) => (
        <section key={id}>
          <h2 className={css.byline}>
            {liveHref ? (
              <Link href={liveHref} title="Open live view">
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
          title={`${String(idle.length)} ${idle.length === 1 ? "agent" : "agents"}, nothing open`}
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
        <Fold title={`${String(finished.length)} finished`} done>
          <WorkRows items={finished} />
        </Fold>
      )}
      {!!results?.length && (
        <section>
          <h2 className={css.byline}>Results</h2>
          <WorkRows items={results} result />
        </section>
      )}
    </section>
  );
}
