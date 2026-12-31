import { personInitials } from "../../shared/person-initials";
import { Link2Off } from "lucide-react";
import { useLocale, useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  FileThumbnail,
  type FileThumbnailPreview,
} from "@lorebay/ui/file-thumbnail";
import { HarnessLogo } from "@lorebay/ui/harness-logo";
import { Tile } from "@lorebay/ui/tile";
import { widgetTint } from "@lorebay/ui/widget-content";
import { type CSSProperties } from "react";

import {
  Empty,
  Pages,
  inScope,
  type WidgetContentProps,
} from "@lorebay/ui/widget-content";
import css from "../widget-content/widget-content.module.css";
import {
  Arrivals,
  arrivalPoints,
  latestResultsSizeLimits,
  type LatestResultsHistoricalArrival,
} from "./latest-results";
import { DotValues } from "../../../primitives/ltr-value";
import {
  StatusLabel,
  resolveStatusLabel,
} from "../../shared/status-label/status-label";
type CoverKind = "page" | "letter" | "slide" | "grid";

export type ResultCard = {
  id: string;
  title: string;
  agent: string;
  agentId?: string;
  agentBareName?: string;
  harness?: string;
  spaceId: string;
  href: string;
  cover: CoverKind;
  preview?: FileThumbnailPreview;
  state: "to-review" | "accepted" | "returned" | "declined" | "delivered";
  ageMinutes: number;
  reviewer?: boolean;
  age: string;
  deliveredOn?: string;
  goal?: string;
  file: string;
  version?: string;
  cantOpenNotice?: string;
};

const isolate = (text: string) => `\u2068${text}\u2069`;

function PaperLines() {
  return (
    <span className={css.paperLines}>
      <i />
      <i />
      <i />
    </span>
  );
}

function ResultCover({ kind }: { kind: CoverKind }) {
  return (
    <span className={css.resultCover} data-kind={kind} aria-hidden="true">
      {kind === "page" && (
        <span className={css.coverPage}>
          <PaperLines />
        </span>
      )}
      {kind === "letter" && (
        <span className={css.coverLetter}>
          <i />
          <PaperLines />
        </span>
      )}
      {kind === "slide" && (
        <span className={css.coverSlide}>
          <i />
          <i />
          <i />
        </span>
      )}
      {kind === "grid" && (
        <span className={css.coverGrid}>
          {Array.from({ length: 24 }, (_, index) => (
            <i key={index} />
          ))}
        </span>
      )}
    </span>
  );
}

function ResultByline({
  name,
  bareName = name,
  agentId,
  harness,
  contributors,
}: {
  name: string;
  bareName?: string;
  agentId?: string;
  harness?: string;
  contributors: WidgetContentProps["contributors"];
}) {
  const record = agentId === undefined ? undefined : contributors[agentId];
  return (
    <span className={css.resultIdentity}>
      <Tile
        aria-hidden="true"
        className={css.resultAgentTile}
        size="sm"
        letter={personInitials(bareName, 1)}
        tone={record?.tint && widgetTint[record.tint]}
      />
      <span>
        <bdi>{name}</bdi>{" "}
        {harness && (
          <HarnessLogo
            harness={harness}
            namedBy={bareName}
            presentation="nested"
            size="row"
          />
        )}
      </span>
    </span>
  );
}

export function HomeLatestResults({
  size,
  phone,
  preview,
  scope,
  resultReview,
  fullList,
  onOpen,
  data,
  spaces,
  contributors,
  order,
}: WidgetContentProps & {
  data: {
    latestResults: readonly ResultCard[];
    reviewedResultId?: string;
    today?: string;
    historicalArrivals?: readonly LatestResultsHistoricalArrival[];
  };
}) {
  const t = useTranslations();
  const locale = useLocale();
  const format = useFormats();
  const stateLabel = (state: ResultCard["state"]) =>
    resolveStatusLabel(t, { object: "review", state })?.label ?? "";
  const stateFor = (record: ResultCard) =>
    record.id === data.reviewedResultId && resultReview
      ? resultReview
      : record.state;
  const records = data.latestResults
    .filter((record) => inScope(scope, record.spaceId))
    .sort(
      (a, b) =>
        (order === "review"
          ? Number(Boolean(b.reviewer) && stateFor(b) === "to-review") -
            Number(Boolean(a.reviewer) && stateFor(a) === "to-review")
          : 0) ||
        (order === "space"
          ? format.compare(
              spaces.find(({ id }) => id === a.spaceId)?.name ?? a.spaceId,
              spaces.find(({ id }) => id === b.spaceId)?.name ?? b.spaceId,
            )
          : 0) ||
        a.ageMinutes - b.ageMinutes,
    );
  const points =
    size === "L" && !phone && data.today
      ? arrivalPoints(
          records,
          (data.historicalArrivals ?? []).filter(({ spaceId }) =>
            inScope(scope, spaceId),
          ),
          data.today,
          locale,
        )
      : undefined;
  const arrivals = points?.some(({ value }) => value > 0) ? (
    <Arrivals points={points} />
  ) : null;
  if (!records.length && !arrivals)
    return (
      <Empty
        name={t("ui.widgets.latestResults.title")}
        message={t("ui.widgets.latestResults.homeEmpty")}
      />
    );

  function shelf(page: readonly ResultCard[]) {
    const columns = fullList ? 4 : 2;
    const shownPage = fullList ? page : page.slice(0, 2);
    return (
      <ul
        className={css.results}
        data-shelf={(phone && !fullList) || undefined}
        data-expanded={fullList || (!preview && size !== "S") || undefined}
        style={
          {
            "--result-count": Math.min(columns, shownPage.length),
          } as CSSProperties
        }
      >
        {shownPage.map((record) => {
          const state = stateFor(record);
          const space =
            spaces.find(({ id }) => id === record.spaceId)?.name ??
            record.spaceId;
          const body = (
            <>
              {record.preview ? (
                <span className={css.resultPreview}>
                  <FileThumbnail preview={record.preview} fit="wide" />
                </span>
              ) : (
                <ResultCover kind={record.cover} />
              )}
              <strong className={css.resultTitle}>{record.title}</strong>
              {(fullList || phone) && (
                <>
                  <ResultByline
                    name={record.agent}
                    bareName={record.agentBareName}
                    agentId={record.agentId}
                    harness={record.harness}
                    contributors={contributors}
                  />
                  <span className={css.resultStateRow}>
                    <span className={css.resultState} data-review={state}>
                      {stateLabel(state)}
                    </span>
                    {record.cantOpenNotice && (
                      <StatusLabel
                        className={css.resultCantOpenMark}
                        object="file"
                        state="cant-open"
                        title={phone ? record.cantOpenNotice : undefined}
                      />
                    )}
                  </span>
                </>
              )}
              {!fullList && !phone && (
                <span className={css.resultCompactMeta}>
                  <ResultByline
                    name={record.agent}
                    bareName={record.agentBareName}
                    agentId={record.agentId}
                    harness={record.harness}
                    contributors={contributors}
                  />
                  {(state === "to-review" || state === "returned") && (
                    <span className={css.resultState} data-review={state}>
                      {stateLabel(state)}
                    </span>
                  )}
                </span>
              )}
              {!fullList && !phone && record.cantOpenNotice && (
                <span
                  className={[css.resultCantOpenNotice, css.resultCantOpenWrap]
                    .filter(Boolean)
                    .join(" ")}
                >
                  <Icon icon={Link2Off} />
                  <span>{record.cantOpenNotice}</span>
                </span>
              )}
              {fullList && (
                <span className={css.resultDetails}>
                  <span>
                    <DotValues values={[space, record.goal]} />
                  </span>
                  <span>
                    <DotValues values={[record.file, record.version]} />
                  </span>
                  {record.cantOpenNotice && (
                    <span className={css.resultCantOpenNotice}>
                      <Icon icon={Link2Off} />
                      <span>{record.cantOpenNotice}</span>
                    </span>
                  )}
                </span>
              )}
            </>
          );
          return (
            <li key={record.id}>
              {preview ? (
                <div className={css.resultTile}>{body}</div>
              ) : (
                <button
                  type="button"
                  className={css.resultTile}
                  onClick={() => {
                    onOpen(
                      record.title,
                      [
                        isolate(space),
                        ...(record.goal ? [isolate(record.goal)] : []),
                        `${record.file}${record.version ? ` ${record.version}` : ""}`,
                        isolate(record.agent),
                        stateLabel(state),
                        ...(record.cantOpenNotice
                          ? [record.cantOpenNotice]
                          : []),
                        t("ui.widgets.latestResults.deliveredAgo", {
                          age: record.age,
                        }),
                      ].join(" · "),
                      record.href,
                      t("ui.widgets.latestResults.openSpaceFiles", {
                        space: isolate(space),
                      }),
                    );
                  }}
                >
                  {body}
                </button>
              )}
            </li>
          );
        })}
      </ul>
    );
  }

  const limit = preview ? 3 : latestResultsSizeLimits[phone ? "phone" : size];
  return (
    <>
      {records.length > 0 &&
        (fullList ? (
          <Pages records={records}>{shelf}</Pages>
        ) : (
          shelf(records.slice(0, limit))
        ))}
      {arrivals}
    </>
  );
}
