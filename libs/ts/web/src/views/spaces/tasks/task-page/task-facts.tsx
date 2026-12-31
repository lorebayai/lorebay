import { useTranslations } from "#translator";
import { useFormats } from "@lorebay/ui/format";
import { Fragment } from "react";
import { FactList } from "@lorebay/ui/fact-list";
import { Icon } from "@lorebay/ui/icon";
import { TaskLink as Link } from "./frame";
import { CalendarDays } from "lucide-react";
import { followRouteLink } from "../../../../shell/route-navigation";
import { Mark, Name } from "./frame";
import type { Fact } from "./model";
import type { TaskView } from "./use-task";
import css from "./page.module.css";

function FactFigure({ fact, view }: { fact: Fact; view: TaskView }) {
  const t = useTranslations();
  if (fact.figure === "off" || fact.figure === "on")
    return (
      <span className={css.goalStatus} data-tone={fact.figure}>
        <i aria-hidden="true" />
        {t(
          fact.figure === "on"
            ? "web.tasks.taskPage.onTrack"
            : "web.tasks.taskPage.offTrack",
        )}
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
            view.scene.status === "returned"
              ? "returned"
              : view.scene.status === "accepted"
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
  const t = useTranslations();
  const format = useFormats();
  const elapsed =
    !compact && view.scene.kind === "now"
      ? view.content.now?.elapsed
      : undefined;
  const facts: readonly Fact[] = elapsed
    ? [
        ...view.scene.facts,
        {
          id: "elapsed",
          label: t("web.tasks.taskPage.workingFor"),
          value: elapsed,
        },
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
                view.scene.status === "returned" &&
                view.earlierVerdicts.some(({ version }) => version === 1)
              ? t("web.tasks.taskPage.bothReturned")
              : fact.sub;
        const hasStructuredRef = Boolean(fact.refParts?.length);
        const hasStructuredSub = Boolean(fact.subParts?.length);
        const structuredAll =
          hasStructuredRef || hasStructuredSub
            ? [...(fact.refParts ?? []), ...(fact.subParts ?? [])]
            : undefined;
        const waitParts =
          !hasStructuredRef &&
          fact.id.startsWith("wait-") &&
          fact.href &&
          detail
            ? detail.split(" · ")
            : undefined;
        const waitRef =
          fact.id.startsWith("wait-") && fact.href
            ? hasStructuredRef
              ? format.list(fact.refParts ?? [], "dot")
              : waitParts && waitParts.length >= 2
                ? waitParts.slice(0, 2).join(" · ")
                : undefined
            : undefined;
        const waitTail = waitRef
          ? hasStructuredRef
            ? hasStructuredSub
              ? format.list(fact.subParts ?? [], "dot")
              : undefined
            : waitParts && waitParts.length > 2
              ? waitParts.slice(2).join(" · ")
              : undefined
          : undefined;
        const shownDetail = waitRef
          ? waitTail
          : structuredAll
            ? format.list(structuredAll, "dot")
            : detail;
        const detailParts = fact.keepSub
          ? waitRef
            ? hasStructuredSub
              ? fact.subParts
              : undefined
            : structuredAll
              ? structuredAll
              : shownDetail?.includes(" · ")
                ? shownDetail.split(" · ")
                : undefined
          : undefined;
        const link = fact.href ? (
          <Link
            className={waitRef ? css.waitLink : undefined}
            href={fact.href}
            variant={compact && !waitRef ? "inline" : undefined}
            onClick={(event) => {
              if (!fact.href) return;
              if (
                event.button === 0 &&
                !event.metaKey &&
                !event.ctrlKey &&
                !event.shiftKey &&
                !event.altKey &&
                view.scene.ask?.kind === "verdict" &&
                fact.id === `wait-${view.scene.ask.id}`
              ) {
                event.preventDefault();
                view.focusReview();
                return;
              }
              followRouteLink(event, fact.href, view.navigate);
            }}
          >
            <span>{fact.who ? <bdi>{fact.value}</bdi> : fact.value}</span>
            {waitRef && <span className={css.waitLinkRef}>{waitRef}</span>}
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
                <Name
                  name={fact.who}
                  label={fact.value}
                  harness={fact.harness}
                />
              </span>
            ) : (
              <Name name={fact.who} label={fact.value} harness={fact.harness} />
            )
          ) : inlineGoal ? (
            <span className={css.goalRow}>
              {version ? String(view.version) : fact.value}
              <FactFigure fact={fact} view={view} />
            </span>
          ) : version ? (
            String(view.version)
          ) : (
            fact.value
          ),
          detail:
            (version || (waitRef && !view.phone)) && shownDetail
              ? t("web.tasks.taskPage.factDetailLead", { detail: shownDetail })
              : detailParts && detailParts.length > 1
                ? detailParts.map((part, index, parts) => (
                    <Fragment key={index}>
                      {index > 0 && " "}
                      <span className={css.factSubPart}>
                        {index < parts.length - 1
                          ? format.list([part, ""], "dot").trimEnd()
                          : part}
                      </span>
                    </Fragment>
                  ))
                : shownDetail,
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
