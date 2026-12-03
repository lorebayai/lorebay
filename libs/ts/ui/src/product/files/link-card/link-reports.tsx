import { Link2Off } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../../icon";
import {
  Avatar,
  AvatarFallback,
  AvatarImage,
} from "../../../primitives/avatar";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import styles from "./link-card.module.css";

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

function joinNames(names: readonly string[]) {
  return names.length < 3
    ? names.join(" and ")
    : `${names.slice(0, -1).join(", ")} and ${names.at(-1) ?? ""}`;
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
  const reported = action?.reported;
  const [lastReported, setLastReported] = useState(reported);
  const [announcement, setAnnouncement] = useState("");
  if (reported !== lastReported) {
    setLastReported(reported);
    setAnnouncement(reported ? reportedAnnouncement : "Withdrew your report.");
  }

  const people = reports?.people ?? [];
  const names = people.map(({ name }) => name);
  if (reports?.additionalCount)
    names.push(`${String(reports.additionalCount)} more`);
  const hasReports = names.length > 0;
  const show = hasReports || Boolean(action?.reported);
  if (!hasReports && !action) return null;

  const viewer =
    action && (action.reported || !hasReports) ? action.viewer : undefined;
  const who = viewer
    ? names.length
      ? `${names.join(", ")} and you`
      : "You"
    : joinNames(names);

  const dates = [
    ...(hasReports ? (reports?.dates ?? []) : []),
    ...(viewer && action ? [action.date] : []),
  ];
  const firstDate = dates[0];
  const lastDate = dates.at(-1);
  const when =
    reports?.dateRange && firstDate && lastDate && dates.length > 1
      ? `${firstDate} to ${lastDate}`
      : viewer
        ? joinNames(dates)
        : dates.join(", ");
  const faces = [...people.slice(0, 3), ...(viewer ? [viewer] : [])];

  const message = `${who} can't open this · reported ${when}`;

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
                    <AvatarFallback>
                      {Array.from(name.trim())[0]}
                    </AvatarFallback>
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
