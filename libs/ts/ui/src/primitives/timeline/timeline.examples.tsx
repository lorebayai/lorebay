import {
  CircleCheck,
  Ellipsis,
  Eraser,
  FilePenLine,
  History,
  Plus,
} from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Button } from "../button";
import { Card } from "../card";
import { IconButton } from "../icon-button";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "../menu";
import { StateChip } from "../state-chip";
import { Tile } from "../tile";
import { Tray } from "../tray";
import { Timeline, TimelineRows, type TimelineProps } from "./timeline";
import styles from "./timeline-stories.module.css";

function TimelineStage({
  label,
  children,
  phone,
  layout = "rail",
}: {
  label: string;
  children: ReactNode;
  phone?: ReactNode;
  layout?: "rail" | "rows";
}) {
  const panel = (
    <Card className={styles.sheet} data-timeline-sheet="">
      {children}
    </Card>
  );

  return (
    <div className={styles.stage} data-timeline-story={layout}>
      <p className={styles.label}>{phone ? "Phone" : label}</p>
      {phone ? (
        <div className={styles.phone} data-timeline-phone="">
          {phone}
          <div className={styles.phoneBody}>{panel}</div>
        </div>
      ) : (
        <Tray>{panel}</Tray>
      )}
    </div>
  );
}

function HistoryActions({
  version,
  onRestore,
}: {
  version: number;
  onRestore: () => void;
}) {
  const ownerLabel = useId();
  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            icon={Ellipsis}
            size="sm"
            label={`More for v${String(version)}`}
          />
        }
      />
      <MenuContent align="end">
        <MenuItem value="restore" onSelect={onRestore}>
          <Icon icon={History} /> Restore this version
        </MenuItem>
        <MenuSeparator />
        <MenuGroup aria-labelledby={ownerLabel}>
          <MenuGroupLabel id={ownerLabel}>Space owners</MenuGroupLabel>
          <MenuItem value="erase" variant="danger">
            <Icon icon={Eraser} /> Erase this version for good…
          </MenuItem>
        </MenuGroup>
      </MenuContent>
    </Menu>
  );
}

type ExampleState = "recent" | "worst" | "single" | "loading";
type ExampleProps = {
  state?: ExampleState;
  title?: string;
  records?: readonly Version[];
  currentContext?: { sponsor: string; taskKey: string };
  harness?: ReactNode;
  phone?: ReactNode;
  renderRestored?: (version: number) => ReactNode;
  renderErased?: (record: {
    id: string;
    actor: string;
    date: ReturnType<typeof dateFor>;
    reason: string;
  }) => ReactNode;
};

type Version = {
  version: number;
  day: string;
  author: string;
  where: string;
  approver?: string;
  current?: boolean;
  erased?: boolean;
};

const versions: Version[] = [
  {
    version: 4,
    day: "Nov 20",
    author: "Harbor",
    where: "on the web",
    approver: "Elena",
    current: true,
  },
  {
    version: 3,
    day: "Nov 12",
    author: "Miles",
    where: "on the step-up page, opened from Claude Code",
    approver: "Dana",
  },
  {
    version: 2,
    day: "Nov 19",
    author: "Elena",
    where: "old drafts",
    erased: true,
  },
  { version: 1, day: "Oct 2", author: "Miles", where: "saved directly" },
];

const days = [
  "Nov 20",
  "Nov 19",
  "Nov 18",
  "Nov 16",
  "Nov 14",
  "Nov 12",
  "Nov 9",
  "Nov 6",
  "Nov 3",
  "Oct 30",
  "Oct 27",
  "Oct 24",
  "Oct 20",
  "Oct 16",
  "Oct 9",
  "Oct 2",
];
const authors = [
  { author: "Miles", where: "saved directly" },
  {
    author: "Maria-Fernanda Oliveira-Castellanos",
    approver: "Priya",
    where: "on the step-up page, opened from Claude Code",
  },
  { author: "Harbor", approver: "Elena", where: "on the web" },
  { author: "Dana", approver: "Alex", where: "on the web" },
] as const;
const worstVersions = Array.from({ length: 40 }, (_, index): Version => {
  const version = 40 - index;
  const day =
    days[Math.min(days.length - 1, Math.floor(index / 2.6))] ?? "Oct 2";
  if (version === 40)
    return {
      version,
      day,
      author: "Harbor",
      where: "on the web",
      approver: "Elena",
      current: true,
    };
  if (version === 33)
    return { version, day, author: "Elena", where: "old drafts", erased: true };
  const author = authors[version % authors.length] ?? authors[0];
  return { ...author, version, day };
});
const singleVersion: Version = {
  version: 1,
  day: "Oct 2",
  author: "Miles",
  where: "saved directly",
  current: true,
};

function dateFor(day: string) {
  const month = day.startsWith("Nov") ? "11" : "10";
  return {
    label: day,
    dateTime: `2026-${month}-${day.slice(4).padStart(2, "0")}`,
  };
}

function restoreMessage(version: number) {
  return (
    <p className={styles.banner} role="status">
      <strong>Restoring v{version} proposed a change.</strong> It waits for
      review like any change.
    </p>
  );
}

export function HistoryExample({
  state = "recent",
  title = "Refund policy",
  records,
  currentContext = { sponsor: "Elena", taskKey: "T-41" },
  harness,
  phone,
  renderRestored = restoreMessage,
  renderErased,
}: ExampleProps) {
  const [restored, setRestored] = useState<number>();
  const data =
    records ??
    (state === "worst"
      ? worstVersions
      : state === "single"
        ? [singleVersion]
        : versions);
  const entries = data.map(
    ({
      version,
      day,
      author,
      where,
      approver,
      erased,
      current,
    }): TimelineProps["entries"][number] => {
      const id = `v${String(version)}`;
      const date = dateFor(day);
      if (erased) {
        return {
          id,
          variant: "deleted",
          icon: Eraser,
          content: renderErased ? (
            renderErased({ id, actor: author, date, reason: where })
          ) : (
            <span className={styles.erased}>
              {id} · erased by {author} ·{" "}
              <time dateTime={date.dateTime}>{day}</time> · {where}
            </span>
          ),
        };
      }
      return {
        id,
        title: id,
        icon: version === 1 ? Plus : current ? CircleCheck : FilePenLine,
        date,
        currentLabel: current ? "current" : undefined,
        inlineAction: current ? undefined : (
          <Button
            size="sm"
            data-timeline-inline-action=""
            onClick={() => {
              setRestored(version);
            }}
          >
            Restore
          </Button>
        ),
        actions: current ? undefined : (
          <HistoryActions
            version={version}
            onRestore={() => {
              setRestored(version);
            }}
          />
        ),
        metadata:
          current && approver ? (
            <>
              <p>
                Written by{" "}
                <b>
                  {author} {harness}
                </b>{" "}
                for {currentContext.sponsor} · from {currentContext.taskKey}
              </p>
              <p>
                approved by {approver} · {approver}'s own agent's work · {where}
              </p>
              <p>
                Summary{" "}
                <span className={styles.summary}>
                  partial refunds → partial refunds capped at $500
                </span>
              </p>
            </>
          ) : (
            <p>
              Written by <b>{author}</b>
              {approver && ` · approved by ${approver}`} · {where}
            </p>
          ),
      };
    },
  );
  return (
    <TimelineStage label={`${title} › History`} phone={phone}>
      <Timeline
        aria-label={`History of ${title}`}
        entries={entries}
        loading={state === "loading"}
        singleMessage="Only one version so far"
        before={restored !== undefined ? renderRestored(restored) : undefined}
      />
    </TimelineStage>
  );
}

export function FileVersionsExample({
  file = "tidewater-invoice-oct.pdf",
  mark = (
    <>
      <Tile letter="L" size="sm" tone="tint-2" />
      Scout
    </>
  ),
  size = "184 KB",
  erased,
  fileHistory,
}: {
  file?: string;
  mark?: ReactNode;
  size?: string;
  erased?: ReactNode;
  fileHistory?: {
    currentAt: string;
    currentTime: string;
    priorDay: string;
    priorSize: string;
  };
}) {
  return (
    <TimelineStage label={`Files › ${file} › Versions`} layout="rows">
      <TimelineRows
        role="group"
        aria-label={`Versions of ${file}`}
        groups={[
          {
            label: "Today",
            rows: [
              {
                id: "v3",
                title: "v3",
                date: {
                  label: fileHistory?.currentTime ?? "9:40 AM",
                  dateTime: fileHistory?.currentAt ?? "2026-11-20T09:40",
                },
                metadata: mark,
                detail: size,
                actions: <StateChip tone="on">Current</StateChip>,
              },
            ],
          },
          {
            label: "This week",
            rows: [
              {
                id: "v2",
                title: "v2",
                date: dateFor(fileHistory?.priorDay ?? "Nov 19"),
                metadata: mark,
                detail: fileHistory?.priorSize ?? "180 KB",
                actions: <Button size="sm">Restore</Button>,
              },
              {
                id: "v1",
                variant: "deleted",
                content: erased ?? (
                  <p className={styles.erasedRow}>
                    <Icon icon={Eraser} />
                    <span className={styles.erased}>
                      v1 deleted by Dana ·{" "}
                      <time dateTime="2026-11-19">Nov 19</time> · too large
                    </span>
                  </p>
                ),
              },
            ],
          },
        ]}
      />
    </TimelineStage>
  );
}
