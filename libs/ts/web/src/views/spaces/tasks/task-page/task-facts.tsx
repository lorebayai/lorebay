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

const keyToken = /^[A-Z]+-\d+$/u;
const leadingKey = /^[A-Z]+-\d+\s*·\s*/u;

function stripKeyTokens(parts: readonly string[], showKeys: boolean): string[] {
  return showKeys
    ? [...parts]
    : parts.filter((part) => !keyToken.test(part.trim()));
}

export function Facts({
  view,
  compact = false,
  omitIds,
  showKeys = false,
}: {
  view: TaskView;
  compact?: boolean;
  omitIds?: readonly string[];
  showKeys?: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const elapsed =
    !compact && view.scene.kind === "now"
      ? view.content.now?.elapsed
      : undefined;
  const allFacts: readonly Fact[] = elapsed
    ? [
        ...view.scene.facts,
        {
          id: "elapsed",
          label: t("web.tasks.taskPage.workingFor"),
          value: elapsed,
        },
      ]
    : view.scene.facts;
  const facts = omitIds?.length
    ? allFacts.filter(({ id }) => !omitIds.includes(id))
    : allFacts;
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
        const shownValue = showKeys
          ? fact.value
          : fact.value.replace(leadingKey, "");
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
        const filteredRefParts = fact.refParts
          ? stripKeyTokens(fact.refParts, showKeys)
          : undefined;
        const filteredSubParts = fact.subParts
          ? stripKeyTokens(fact.subParts, showKeys)
          : undefined;
        const structuredAll =
          hasStructuredRef || hasStructuredSub
            ? [...(filteredRefParts ?? []), ...(filteredSubParts ?? [])]
            : undefined;
        const waitParts =
          !hasStructuredRef &&
          fact.id.startsWith("wait-") &&
          fact.href &&
          detail
            ? detail.split(" · ")
            : undefined;
        const waitLinkParts =
          waitParts && waitParts.length >= 2
            ? stripKeyTokens(waitParts.slice(0, 2), showKeys)
            : undefined;
        const waitTailParts =
          waitParts && waitParts.length > 2
            ? stripKeyTokens(waitParts.slice(2), showKeys)
            : undefined;
        const waitRef =
          fact.id.startsWith("wait-") && fact.href
            ? hasStructuredRef
              ? filteredRefParts?.length
                ? format.list(filteredRefParts, "dot")
                : undefined
              : waitLinkParts?.length
                ? waitLinkParts.join(" · ")
                : undefined
            : undefined;
        const waitTail = waitRef
          ? hasStructuredRef
            ? filteredSubParts?.length
              ? format.list(filteredSubParts, "dot")
              : undefined
            : waitTailParts?.length
              ? waitTailParts.join(" · ")
              : undefined
          : undefined;
        const filteredDetail =
          detail && !showKeys && detail.includes(" · ")
            ? stripKeyTokens(detail.split(" · "), false).join(" · ") ||
              undefined
            : detail && !showKeys && keyToken.test(detail.trim())
              ? undefined
              : detail;
        const shownDetail = waitRef
          ? waitTail
          : structuredAll
            ? structuredAll.length
              ? format.list(structuredAll, "dot")
              : undefined
            : filteredDetail;
        const detailParts = fact.keepSub
          ? waitRef
            ? hasStructuredSub
              ? filteredSubParts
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
            <span>{fact.who ? <bdi>{shownValue}</bdi> : shownValue}</span>
            {waitRef && <span className={css.waitLinkRef}>{waitRef}</span>}
          </Link>
        ) : undefined;
        return {
          id: fact.id,
          label: fact.label,
          value: link ? (
            fact.who ? (
              <span
                className={css.compactFactActor}
                data-sponsor={fact.id === "sponsor" || undefined}
              >
                <Mark
                  name={fact.who}
                  harness={fact.harness}
                  size={fact.id === "sponsor" ? "md" : "sm"}
                />
                {link}
              </span>
            ) : inlineGoal ? (
              <span className={css.goalRow}>
                {link}
                <FactFigure fact={fact} view={view} />
              </span>
            ) : (
              link
            )
          ) : fact.who ? (
            <span
              className={css.compactFactActor}
              data-sponsor={fact.id === "sponsor" || undefined}
            >
              <Mark
                name={fact.who}
                harness={fact.harness}
                size={fact.id === "sponsor" ? "md" : "sm"}
              />
              <Name name={fact.who} label={shownValue} />
            </span>
          ) : inlineGoal ? (
            <span className={css.goalRow}>
              {version ? String(view.version) : shownValue}
              <FactFigure fact={fact} view={view} />
            </span>
          ) : version ? (
            String(view.version)
          ) : (
            shownValue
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
            !inlineGoal && fact.figure ? (
              <FactFigure fact={fact} view={view} />
            ) : undefined,
        };
      })}
    />
  );
  return compact ? <div className={css.compactFacts}>{list}</div> : list;
}
