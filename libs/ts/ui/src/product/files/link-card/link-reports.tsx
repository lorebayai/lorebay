import { useTranslations } from "#translator";
import { Link2Off } from "lucide-react";
import { useState } from "react";
import { useFormats, type Formats } from "../../../format";
import { Icon } from "../../../icon";
import type { Translate } from "../../../../messages";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { joinNames } from "../../shared/join-names";
import { personInitials } from "../../shared/person-initials";
import { personLabel } from "../../shared/person-label";
import styles from "./link-card.module.css";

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
    dates.length > 0 ? dates.join(", ") : t("ui.files.linkReports.today");
  return t(
    reports.length > 1
      ? "ui.files.linkReports.cantOpenNoticeMultiple"
      : "ui.files.linkReports.cantOpenNotice",
    { reporters, when },
  );
}

export interface LinkReporter {
  id: string;
  name: string;
  imageSrc?: string;
}

export interface LinkAccessReports {
  people: readonly LinkReporter[];
  additionalCount?: number;
  dates: readonly [string, ...string[]];
  dateRange?: boolean;
}

export interface LinkReportAction {
  viewer: LinkReporter;
  reported: boolean;
  /** The viewer's report date, such as “today.” */
  date: string;
  /** Apply a successful change to `reported` and surface any failure. Pending Promises block repeat presses. */
  onChange: (reported: boolean) => void | Promise<void>;
}

export function LinkReports({
  reports,
  action,
  reportedAnnouncement,
}: {
  reports?: LinkAccessReports;
  action?: LinkReportAction;
  /** Announced when the viewer reports the link, such as “Reported that you can't open PR #482. Elena is told.” */
  reportedAnnouncement: string;
}) {
  const t = useTranslations();
  const format = useFormats();
  const reported = action?.reported;
  const [lastReported, setLastReported] = useState(reported);
  const [announcementKind, setAnnouncementKind] = useState<
    "reported" | "withdrew" | undefined
  >();
  if (reported !== lastReported) {
    setLastReported(reported);
    setAnnouncementKind(reported ? "reported" : "withdrew");
  }
  const announcement =
    announcementKind === "reported"
      ? reportedAnnouncement
      : announcementKind === "withdrew"
        ? t("ui.files.linkReports.withdrewReport")
        : "";

  const people = reports?.people ?? [];
  const names = people.map(({ name }) => `\u2068${name}\u2069`);
  if (reports?.additionalCount)
    names.push(
      t("ui.files.linkReports.more", {
        count: format.number(reports.additionalCount),
      }),
    );
  const hasReports = names.length > 0;
  const show = hasReports || Boolean(action?.reported);
  if (!hasReports && !action) return null;

  const viewer =
    action && (action.reported || !hasReports) ? action.viewer : undefined;
  const who = viewer
    ? names.length
      ? t("ui.files.linkReports.namesAndYou", {
          names: format.list(names, "comma"),
        })
      : t("ui.files.linkReports.you")
    : joinNames(t, names);

  const dates = [
    ...(hasReports ? (reports?.dates ?? []) : []),
    ...(viewer && action ? [action.date] : []),
  ];
  const firstDate = dates[0];
  const lastDate = dates.at(-1);
  const when =
    reports?.dateRange && firstDate && lastDate && dates.length > 1
      ? t("ui.files.linkReports.dateRange", {
          start: firstDate,
          end: lastDate,
        })
      : viewer
        ? joinNames(t, dates)
        : format.list(dates, "comma");
  const faces = [...people.slice(0, 3), ...(viewer ? [viewer] : [])];

  const message = t.rich("ui.files.linkReports.notice", {
    who: () => <bdi>{who}</bdi>,
    when,
  });

  return (
    <>
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
      <div
        className={styles.fold}
        data-open={show ? "" : undefined}
        inert={!show}
      >
        <div className={styles.foldInner}>
          <p className={styles.notice}>
            <Icon icon={Link2Off} className={styles.reportIcon} />
            {faces.length > 0 && (
              <span className={styles.faces} aria-hidden="true">
                {faces.map(({ id, name, imageSrc }) => (
                  <Avatar key={id} size="xs" className={styles.avatar}>
                    {imageSrc && <AvatarImage src={imageSrc} alt="" />}
                    <AvatarFallback>{personInitials(name)}</AvatarFallback>
                  </Avatar>
                ))}
              </span>
            )}
            <span>{message}</span>
          </p>
        </div>
      </div>
    </>
  );
}
