import type { Translate } from "../../../../messages";
import type { Formats } from "../../../format";
import { personLabel } from "../../shared/person-label";

export interface LinkReportEntry {
  readonly person_id: string;
  readonly name: string;
  readonly former?: boolean;
  readonly reported_at: string;
}

export function linkReportDisplayName(
  t: Translate,
  report: { readonly name: string; readonly former?: boolean },
): string {
  if (report.former) return personLabel(t, report);
  return report.name;
}

/** Formats active link reports as a plain localized sentence matching the link card and CLI. */
export function formatLinkReports(
  t: Translate,
  format: Pick<Formats, "list" | "monthDay">,
  reports: readonly LinkReportEntry[],
): string | undefined {
  if (reports.length === 0) return undefined;
  const reporters = format.list(
    reports.map((report) => `\u2068${linkReportDisplayName(t, report)}\u2069`),
    "and",
  );
  const dates: string[] = [];
  for (const report of reports) {
    const day = format.monthDay(report.reported_at);
    if (day && !dates.includes(day)) dates.push(day);
  }
  const when =
    dates.length > 0
      ? format.list(dates, "comma")
      : t("ui.files.linkReports.today");
  return t(
    reports.length > 1
      ? "ui.files.linkReports.cantOpenNoticeMultiple"
      : "ui.files.linkReports.cantOpenNotice",
    { reporters, when },
  );
}
