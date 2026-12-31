"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { Figure } from "../../../patterns/figure";
import { StatusLabel } from "../../shared/status-label";
import {
  Count,
  Person,
  Rows,
  sizeLimit,
  type OpenRecord,
  type WidgetContentProps,
} from "../widget-content";
import { DoneLatelyFigure } from "./done-lately";
import {
  doneLatelyTotals,
  type DoneLatelyVisibilityInput,
} from "./done-lately-data";
import css from "./done-lately.module.css";

export type HomeOutcome = { id: string; title: string } & (
  | { kind: "goal"; spaceName: string }
  | { kind: "result"; actor: string; detail: string; href: string }
);

type Props = Pick<
  WidgetContentProps,
  "size" | "phone" | "preview" | "fullList" | "contributors"
> & {
  input: DoneLatelyVisibilityInput;
  records: readonly HomeOutcome[];
  kind?: HomeOutcome["kind"];
  onOpen: OpenRecord;
};

export function HomeDoneLately({
  input,
  records,
  kind,
  size,
  phone,
  preview,
  fullList,
  contributors,
  onOpen,
}: Props) {
  const t = useTranslations();
  const format = useFormats();
  const counts = doneLatelyTotals(input);
  const showGoal = kind !== "result" && counts.goalsAchieved !== undefined;
  const showResult = kind !== "goal";
  const showTrend = showResult && size === "L" && !phone && !fullList;
  const isCompactHome = !fullList && !phone && size !== "L";

  return (
    <>
      <div className={css.outcomes} data-trend={showTrend || undefined}>
        <Figure name={t("ui.homeOnlyWidgets.doneLately.outcomesThisWeek")}>
          {isCompactHome ? (
            <div className={css.stackedCounts}>
              {showResult && counts.resultsAccepted > 0 && (
                <p className={css.stackedCount}>
                  <strong>{format.number(counts.resultsAccepted)}</strong>
                  <span>
                    {t("ui.homeOnlyWidgets.doneLately.resultsAccepted", {
                      count: counts.resultsAccepted,
                    })}
                  </span>
                </p>
              )}
              {showGoal &&
                counts.goalsAchieved !== undefined &&
                counts.goalsAchieved > 0 && (
                  <p className={css.stackedCount}>
                    <strong>{format.number(counts.goalsAchieved)}</strong>
                    <span>
                      {t("ui.homeOnlyWidgets.doneLately.goalsAchieved", {
                        count: counts.goalsAchieved,
                      })}
                    </span>
                  </p>
                )}
            </div>
          ) : (
            <div className={css.countPair}>
              {showGoal && counts.goalsAchieved !== undefined && (
                <Count
                  value={format.number(counts.goalsAchieved)}
                  label={t("ui.homeOnlyWidgets.doneLately.goalsAchieved", {
                    count: counts.goalsAchieved,
                  })}
                />
              )}
              {showResult && (
                <Count
                  value={format.number(counts.resultsAccepted)}
                  label={t("ui.homeOnlyWidgets.doneLately.resultsAccepted", {
                    count: counts.resultsAccepted,
                  })}
                />
              )}
            </div>
          )}
        </Figure>
        {showTrend && <DoneLatelyFigure input={input} compact />}
      </div>
      {showResult && fullList && <DoneLatelyFigure input={input} />}
      {!phone && !isCompactHome && (size !== "S" || fullList) && (
        <Rows
          preview={preview}
          rows={records
            .filter((record) => !kind || record.kind === kind)
            .slice(0, fullList ? undefined : sizeLimit[size])
            .map((record) =>
              record.kind === "goal"
                ? {
                    id: record.id,
                    title: record.title,
                    note: record.spaceName,
                    mark: <StatusLabel object="goal" state="achieved" />,
                  }
                : {
                    id: record.id,
                    title: record.title,
                    note: (
                      <Person name={record.actor} contributors={contributors} />
                    ),
                    mark: <StatusLabel object="review" state="accepted" />,
                    open: () => {
                      onOpen(record.title, record.detail, record.href);
                    },
                  },
            )}
        />
      )}
    </>
  );
}
