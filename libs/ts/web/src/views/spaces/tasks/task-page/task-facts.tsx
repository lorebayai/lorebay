import { Fragment } from "react";
import { FactList } from "@lorebay/ui/fact-list";
import { Icon } from "@lorebay/ui/icon";
import { TaskLink as Link } from "./frame";
import { CalendarDays } from "lucide-react";
import { Mark, Name, Named } from "./frame";
import type { Fact } from "./model";
import type { TaskView } from "./use-task";
import css from "./page.module.css";

function FactFigure({ fact, view }: { fact: Fact; view: TaskView }) {
  if (fact.figure === "off" || fact.figure === "on")
    return (
      <span className={css.goalStatus} data-tone={fact.figure}>
        <i aria-hidden="true" />
        {fact.figure === "on" ? "On track" : "Off track"}
      </span>
    );
  if (fact.who) return <Mark name={fact.who} />;
  if (fact.figure === "versions")
    return (
      <span className={css.versions} aria-hidden="true">
        {view.version > 1 && (
          <i
            data-state={
              view.earlierVerdicts.some(({ version }) => version < view.version)
                ? "returned"
                : "open"
            }
          />
        )}
        <i
          data-state={
            view.scene.word === "Returned"
              ? "returned"
              : view.scene.word === "Accepted"
                ? "accepted"
                : "open"
          }
        />
      </span>
    );
  if (fact.figure)
    return (
      <span className={css.day} aria-hidden="true">
        <Icon icon={CalendarDays} />
      </span>
    );
  return null;
}

export function Facts({
  view,
  compact = false,
}: {
  view: TaskView;
  compact?: boolean;
}) {
  const elapsed =
    !compact && view.scene.kind === "now"
      ? view.content.now?.elapsed
      : undefined;
  const facts: readonly Fact[] = elapsed
    ? [
        ...view.scene.facts,
        { id: "elapsed", label: "Working for", value: elapsed },
      ]
    : view.scene.facts;
  if (!facts.length) return null;
  const list = (
    <FactList
      phone={view.phone}
      variant={compact ? "detail" : undefined}
      facts={facts.map((fact) => {
        const version = fact.id === "version";
        const inlineGoal =
          view.phone &&
          !compact &&
          (fact.figure === "on" || fact.figure === "off");
        const detail = !version
          ? fact.sub
          : view.version === 1 || view.stale
            ? undefined
            : view.version === 2 &&
                view.scene.word === "Returned" &&
                view.earlierVerdicts.some(({ version }) => version === 1)
              ? "Both returned"
              : fact.sub;
        const link = fact.href ? (
          <Link
            href={fact.href}
            variant={compact ? "inline" : undefined}
            onClick={(event) => {
              if (
                event.metaKey ||
                event.ctrlKey ||
                event.shiftKey ||
                event.altKey ||
                !fact.href
              )
                return;
              event.preventDefault();
              view.navigate(fact.href);
            }}
          >
            {fact.value}
          </Link>
        ) : undefined;
        return {
          id: fact.id,
          label: fact.label,
          value: link ? (
            inlineGoal ? (
              <span className={css.goalRow}>
                {link}
                <FactFigure fact={fact} view={view} />
              </span>
            ) : (
              link
            )
          ) : fact.who ? (
            compact || view.phone ? (
              <span
                className={css.compactFactActor}
                data-sponsor={fact.id === "sponsor" || undefined}
              >
                <Mark
                  name={fact.who}
                  size={fact.id === "sponsor" ? "md" : "sm"}
                />
                <Name name={fact.who} label={fact.value} />
              </span>
            ) : (
              <Name name={fact.who} label={fact.value} />
            )
          ) : inlineGoal ? (
            <span className={css.goalRow}>
              <Named>{version ? String(view.version) : fact.value}</Named>
              <FactFigure fact={fact} view={view} />
            </span>
          ) : (
            <Named>{version ? String(view.version) : fact.value}</Named>
          ),
          detail:
            version && detail
              ? `· ${detail}`
              : fact.keepSub && detail?.includes(" · ")
                ? detail.split(" · ").map((part, index, parts) => (
                    <Fragment key={index}>
                      {index > 0 && " "}
                      <span className={css.factSubPart}>
                        {index < parts.length - 1 ? `${part}\u00a0·` : part}
                      </span>
                    </Fragment>
                  ))
                : detail,
          keepDetail: fact.keepSub,
          figure:
            !inlineGoal &&
            ((fact.who && !compact && !view.phone) || fact.figure) ? (
              <FactFigure fact={fact} view={view} />
            ) : undefined,
        };
      })}
    />
  );
  return compact ? <div className={css.compactFacts}>{list}</div> : list;
}
