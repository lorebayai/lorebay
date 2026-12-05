import { Icon } from "@lorebay/ui/icon";
import { BarSeries } from "@lorebay/ui/bar-series";
import { Button } from "@lorebay/ui/button";
import { CopyButton } from "@lorebay/ui/copy-button";
import type { EvidenceForChecksProps } from "@lorebay/ui/evidence-for-checks";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { LatestResultsSample } from "@lorebay/ui/latest-results";
import { MeterGauge } from "@lorebay/ui/meter";
import { Rows } from "@lorebay/ui/widget-content";
import { ChevronRight, Link2 } from "lucide-react";
import css from "../../spaces/space-content.module.css";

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
    limit: number;
    local?: string;
    parts?: readonly (readonly [string, string])[];
    trend?: readonly number[];
    trim?: { enabled: boolean; open: () => void };
  };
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
            <CopyButton
              text={content.prompt}
              label="Copy a prompt for your agent"
              size="page-action"
              variant="primary"
            />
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
      const stop = `New files stop at ${gb(data.limit)}`;
      const percentage =
        data.limit > 0
          ? ` (${amount.format((data.value / data.limit) * 100)}%)`
          : "";
      const reading = `${data.namespace} ${amount.format(data.value)} of ${gb(data.limit)}${percentage}`;
      return (
        <div className={css.storage}>
          <MeterGauge
            name={`${data.namespace} storage`}
            value={data.value}
            max={data.limit}
            formatValue={gb}
            label={
              data.local ? (
                <>
                  <strong>{data.local} GB here</strong> · {reading}
                </>
              ) : (
                reading
              )
            }
            context={stop}
            valueText={`${reading}. ${stop}.`}
            end={stop}
            tickLabels={false}
          />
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
          {data.value >= data.limit && (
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
              max={Math.max(data.limit, ...data.trend)}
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
        </div>
      );
    }
    default:
      return null;
  }
}
