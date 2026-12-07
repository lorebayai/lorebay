import { Icon } from "@lorebay/ui/icon";
import { BarSeries } from "@lorebay/ui/bar-series";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import type { EvidenceForChecksProps } from "@lorebay/ui/evidence-for-checks";
import { FileShelf } from "@lorebay/ui/file-shelf";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import {
  LatestResultsSample,
  type LatestResultsOrder,
  type LatestResultsProps,
} from "@lorebay/ui/latest-results";
import { AgentMark } from "@lorebay/ui/agent-mark";
import { ManualCopy } from "@lorebay/ui/manual-copy";
import { MeterGauge } from "@lorebay/ui/meter";
import { calendarDay } from "@lorebay/ui/timeline-chart";
import { WidgetFrame } from "@lorebay/ui/widget-frame";
import { Rows } from "@lorebay/ui/widget-content";
import { Archive, ChevronRight, Link2 } from "lucide-react";
import { useState, type ReactNode } from "react";
import css from "../../spaces/space-content.module.css";
import filesCss from "./files-page-view.module.css";

const resultOrders = [
  { value: "newest-delivered", label: "Newest delivered" },
  { value: "for-me-first", label: "For me first" },
  { value: "by-space", label: "By space" },
] as const;
const spaceName = new Intl.Collator("en-US");
const arrivalDay = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});

export function LatestFileResults({
  results,
  spaceResults,
  spaceId,
  limit,
  historicalArrivals,
  today,
  readerId,
  figures,
  size,
  menu,
  onSeeAll,
  onOpenResult,
}: Pick<
  LatestResultsProps,
  | "results"
  | "historicalArrivals"
  | "today"
  | "readerId"
  | "size"
  | "menu"
  | "onOpenResult"
> & {
  spaceId: string;
  limit: number;
  spaceResults: LatestResultsProps["results"];
  figures: boolean;
  onSeeAll?: () => void;
}) {
  const [order, setOrder] = useState<LatestResultsOrder>("newest-delivered");
  const displayed = [...results]
    .sort((a, b) => {
      const newest = a.ageMinutes - b.ageMinutes;
      if (order === "for-me-first")
        return (
          Number(b.waitsOnId === readerId) - Number(a.waitsOnId === readerId) ||
          newest
        );
      if (order === "by-space")
        return spaceName.compare(a.space.name, b.space.name) || newest;
      return newest;
    })
    .slice(0, limit);
  const points =
    figures && size === "L"
      ? (() => {
          const counts = new Map<string, number>();
          for (const { spaceId: id, date, count } of historicalArrivals ?? []) {
            if (id === spaceId)
              counts.set(date, (counts.get(date) ?? 0) + count);
          }
          for (const { deliveredOn } of spaceResults)
            counts.set(deliveredOn, (counts.get(deliveredOn) ?? 0) + 1);
          const end = calendarDay(today);
          return Array.from({ length: 30 }, (_, index) => {
            const date = new Date((end - 29 + index) * 86_400_000);
            const id = date.toISOString().slice(0, 10);
            return {
              id,
              label: arrivalDay.format(date),
              value: counts.get(id) ?? 0,
              incomplete: index === 29,
            };
          });
        })()
      : undefined;
  const hasArrivals = points?.some(({ value }) => value > 0);

  return (
    <WidgetFrame
      title="Latest results"
      headingLevel={2}
      size={size}
      cardClassName={[
        filesCss.latestCard,
        size === "phone" && filesCss.latestPhoneCard,
      ]
        .filter(Boolean)
        .join(" ")}
      state={
        !displayed.length && !hasArrivals
          ? {
              kind: "empty",
              message: "No results yet",
              illustration: <LatestResultsSample />,
            }
          : undefined
      }
      menu={{
        ...menu,
        order: {
          value: order,
          options: resultOrders,
          onChange: (value) => {
            const next = resultOrders.find((option) => option.value === value);
            if (next) setOrder(next.value);
          },
        },
      }}
      headerActions={
        onSeeAll && (
          <Button variant="ghost" size="sm" onClick={onSeeAll}>
            See all
          </Button>
        )
      }
    >
      {displayed.length > 0 && (
        <FileShelf
          title="Latest results"
          variant="deliveries"
          items={displayed.map((result) => ({
            id: result.id,
            title: result.title,
            preview: result.file.preview ?? {
              kind: "kind",
              icon: Archive,
              extension: result.file.kind,
              size: result.file.facts,
            },
            author: <AgentMark {...result.agent} nested />,
            state: result.review === "to-review" ? "To review" : undefined,
            href: result.href,
            onOpen:
              onOpenResult &&
              (() => {
                onOpenResult(result);
              }),
          }))}
        />
      )}
      {hasArrivals && points && (
        <div className={filesCss.arrivals}>
          <span>
            Files delivered <small>Last 30 days</small>
          </span>
          <BarSeries
            name="Files delivered over 30 days"
            points={points}
            unit="count"
            values="none"
            height={36}
            ticks="none"
          />
        </div>
      )}
    </WidgetFrame>
  );
}

type FileRow = { id: string; title: string; note?: string; open?: () => void };
export type FileWidgetData = {
  isLead: boolean;
  prompt?: string;
  pins: readonly PinnedRecord[];
  access: readonly FileRow[];
  evidence: Pick<
    EvidenceForChecksProps,
    "goals" | "evidence" | "accessReports"
  >;
  storage: {
    namespace: string;
    value: number;
    limit?: number;
    local?: string;
    parts?: readonly (readonly [string, string])[];
    trend?: readonly number[];
    trim?: { enabled: boolean; open: () => void };
  };
  storageFooter?: ReactNode;
  limitLineEnd?: ReactNode;
};
export function FileWidgetBody({
  kind,
  content,
}: {
  kind: string;
  content: FileWidgetData;
}) {
  switch (kind) {
    case "latest":
      return (
        <>
          <LatestResultsSample />
          <p>Your agents’ results show here.</p>
          {content.prompt && (
            <FilePromptCopy key={content.prompt} prompt={content.prompt} />
          )}
        </>
      );
    case "access":
      return content.access.length ? (
        <Rows
          rows={content.access.map((row) => ({
            ...row,
            icon: <Icon icon={Link2} />,
            mark: <Icon icon={ChevronRight} />,
          }))}
        />
      ) : (
        <p>No links reported</p>
      );
    case "pinned":
      return (
        <>
          <p>Nothing pinned yet</p>
          {content.isLead && <p>Owners and admins pin files here</p>}
        </>
      );
    case "storage": {
      const data = content.storage;
      const amount = new Intl.NumberFormat("en-US", {
        maximumFractionDigits: 2,
      });
      const gb = (value: number) => `${amount.format(value)} GB`;
      const { limit } = data;
      const stop = limit === undefined ? "" : `New files stop at ${gb(limit)}`;
      const percentage =
        limit !== undefined && limit > 0
          ? ` (${amount.format((data.value / limit) * 100)}%)`
          : "";
      const reading =
        limit === undefined
          ? `${data.namespace} ${gb(data.value)}`
          : `${data.namespace} ${amount.format(data.value)} of ${gb(limit)}${percentage}`;
      const label = data.local ? (
        <>
          <strong>{data.local} GB here</strong> · {reading}
        </>
      ) : (
        reading
      );
      return (
        <div className={css.storage}>
          {limit === undefined ? (
            <p>{label}</p>
          ) : (
            <>
              <MeterGauge
                name={`${data.namespace} storage`}
                value={data.value}
                max={limit}
                formatValue={gb}
                label={label}
                context={stop}
                valueText={`${reading}. ${stop}.`}
                end={stop}
                tickLabels={false}
              />
              {content.limitLineEnd}
            </>
          )}
          {data.parts && (
            <ul className={css.fileRows}>
              {data.parts.map(([label, amount]) => (
                <li key={label} className={css.spread}>
                  <span>{label}</span>
                  <strong>{amount} GB</strong>
                </li>
              ))}
            </ul>
          )}
          {limit !== undefined && data.value >= limit && (
            <p>
              At the limit, agents can’t store new files. Links still work, and
              everything stays viewable.
            </p>
          )}
          {data.trend && (
            <BarSeries
              name="Storage over 12 weeks"
              points={data.trend.map((value, index) => ({
                id: String(index),
                label: `Week ${String(index + 1)}`,
                value,
              }))}
              max={Math.max(data.limit ?? 0, ...data.trend)}
              height={56}
              unit={(value) => `${String(value)} GB`}
              values="none"
              ticks="ends"
            />
          )}
          {data.trim && (
            <Button
              variant="ghost"
              size="page-action"
              disabled={!data.trim.enabled}
              onClick={data.trim.open}
            >
              Trim older versions
            </Button>
          )}
          {content.storageFooter}
        </div>
      );
    }
    default:
      return null;
  }
}

function FilePromptCopy({ prompt }: { prompt: string }) {
  const [manualPrompt, setManualPrompt] = useState<string>();
  return (
    <>
      <CopyButton
        text={prompt}
        label="Copy a prompt for your agent"
        size="page-action"
        variant="primary"
        onResult={(result) => {
          setManualPrompt(result === "failed" ? prompt : undefined);
        }}
      />
      {manualPrompt !== undefined && (
        <ManualCopy value={manualPrompt} label="File prompt" />
      )}
    </>
  );
}
