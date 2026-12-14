import { InlineOverflow } from "../../styles/inline-overflow";
import {
  Archive,
  ArrowDownWideNarrow,
  ArrowRight,
  ArrowUpNarrowWide,
  BookOpen,
  Check,
  Ellipsis,
  FileText,
  Folder,
  Inbox,
  Layers,
  Link,
  ListChecks,
  Newspaper,
  Pin,
  PinOff,
  SlidersHorizontal,
  Target,
} from "lucide-react";
import { useEffect, useId, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Badge } from "../badge";
import { Button } from "../button";
import { Card } from "../card";
import { IconButton } from "../icon-button";
import { Kbd } from "../kbd";
import { StateChip } from "../state-chip";
import { Tag } from "../tag";
import { Tooltip, TooltipContent, TooltipTrigger } from "../tooltip";
import { Tray, TrayHeader } from "../tray";
import { VisuallyHidden } from "../visually-hidden";
import {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuItemIndicator,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
  type MenuProps,
} from "./menu";
import styles from "./menu-stories.module.css";

const goalName = "Vendor payments";

function ArchiveAction({ owner, phone }: { owner: string; phone: boolean }) {
  const reasonId = useId();
  const [firstName = owner] = owner.split(" ");
  const reason = `Only ${firstName}, its owner, can archive it.`;
  const item = (
    <MenuItem
      value="archive"
      label="Archive goal"
      variant="danger"
      className={styles.archive}
      aria-describedby={phone ? reasonId : undefined}
      disabled
    >
      <Icon icon={Archive} />
      <span className={styles.archiveLabel}>
        <span>Archive goal</span>
        <span id={reasonId} className={styles.reason} aria-hidden="true">
          {reason}
        </span>
      </span>
    </MenuItem>
  );

  return phone ? (
    item
  ) : (
    <Tooltip>
      <TooltipTrigger render={item} />
      <TooltipContent side="top" align="center">
        {reason}
      </TooltipContent>
    </Tooltip>
  );
}

export type RowActionsExampleProps = Pick<
  MenuProps,
  "defaultOpen" | "presentation"
> & {
  owner?: string;
  goal?: string;
  space?: string;
  url?: string;
  alternateOrganization?: string;
  status?: ReactNode;
  progress?: ReactNode;
  renderFrame?: (body: ReactNode) => ReactNode;
  disabled?: boolean;
  worst?: boolean;
};

export function RowActionsExample({
  presentation = "popover",
  defaultOpen = true,
  owner = "Dana Brooks",
  goal = goalName,
  space = "Ops & support",
  url = "https://lorebay.example.com/rowanfield/ops/goals/G-1",
  alternateOrganization = "Rowanfield Holdings International Research & Development",
  status,
  progress,
  renderFrame,
  disabled,
  worst,
}: RowActionsExampleProps) {
  const phone = presentation === "sheet";
  const [open, setOpen] = useState(defaultOpen);
  const [pinned, setPinned] = useState(false);
  const [copyStatus, setCopyStatus] = useState<"idle" | "copied" | "failed">(
    "idle",
  );
  const requests = worst ? 1284 : 1;
  const requestsCountId = useId();
  const move = worst ? `Move to ${alternateOrganization}…` : "Move to…";

  useEffect(() => {
    if (!open || copyStatus !== "copied") return;
    const timer = setTimeout(() => {
      setOpen(false);
    }, 1200);
    return () => {
      clearTimeout(timer);
    };
  }, [open, copyStatus]);

  async function copyLink() {
    if (copyStatus === "copied") return;
    try {
      await navigator.clipboard.writeText(url);
      setCopyStatus("copied");
    } catch {
      setCopyStatus("failed");
    }
  }

  const body = (
    <Menu
      presentation={presentation}
      open={open}
      onOpenChange={(next) => {
        if (next) setCopyStatus("idle");
        setOpen(next);
      }}
    >
      <Tray>
        <TrayHeader icon={Target} heading={<h2>Goals</h2>} />
        <Card size="tight">
          <div className={styles.goal}>
            <div className={styles.goalCopy}>
              <span>{goal}</span>
              <InlineOverflow as="span" className={styles.owner}>
                {space} · {owner}
              </InlineOverflow>
            </div>
            {status ?? <StateChip tone="risk">At risk</StateChip>}
            <MenuTrigger
              className={styles.more}
              disabled={disabled}
              render={
                <IconButton
                  icon={Ellipsis}
                  size="sm"
                  label={`Actions for ${goal}`}
                />
              }
            />
            <div className={styles.progress}>
              {progress ?? (
                <>
                  <span className={styles.track} aria-hidden="true" />
                  <span>2 of 5</span>
                </>
              )}
            </div>
          </div>
        </Card>
      </Tray>
      <VisuallyHidden role="status">
        {copyStatus === "copied" && "Link copied"}
        {copyStatus === "failed" && "Could not copy link"}
      </VisuallyHidden>
      <MenuContent align="end" aria-label={goal} className={styles.actions}>
        <MenuItem value="open" label="Open">
          <Icon icon={ArrowRight} />
          <span className={styles.label}>Open</span>
          <Kbd label="Enter" className={styles.key} aria-hidden="true">
            ↵
          </Kbd>
        </MenuItem>
        <MenuItem
          value="copy"
          closeOnSelect={false}
          onSelect={copyLink}
          data-copied={copyStatus === "copied" || undefined}
          className={styles.copy}
        >
          <Icon icon={copyStatus === "copied" ? Check : Link} />
          <span className={styles.label}>
            {copyStatus === "copied"
              ? "Copied"
              : copyStatus === "failed"
                ? "Could not copy link"
                : "Copy link"}
          </span>
        </MenuItem>
        <MenuItem
          value="pin"
          onSelect={() => {
            setPinned((current) => !current);
          }}
        >
          <Icon icon={pinned ? PinOff : Pin} />
          <span className={styles.label}>
            {pinned ? "Unpin from Home" : "Pin to Home"}
          </span>
        </MenuItem>
        <MenuItem
          value="requests"
          label="Requests"
          aria-describedby={requestsCountId}
        >
          <Icon icon={Inbox} />
          <span className={styles.label}>Requests</span>
          <Badge count={requests} aria-hidden="true" />
          <VisuallyHidden id={requestsCountId} aria-hidden="true">
            {requests} waiting on you
          </VisuallyHidden>
        </MenuItem>
        <MenuItem
          value="updates"
          label="Updates"
          aria-label="Updates, new since you looked"
        >
          <Icon icon={Newspaper} />
          <span className={styles.label}>Updates</span>
          <Badge variant="dot" className={styles.dot} />
        </MenuItem>
        <MenuItem value="move">
          <Icon icon={Folder} />
          <span className={styles.label}>{move}</span>
        </MenuItem>
        <MenuSeparator />
        <ArchiveAction owner={owner} phone={phone} />
      </MenuContent>
    </Menu>
  );

  return renderFrame ? (
    renderFrame(body)
  ) : (
    <div className={phone ? styles.phoneStage : styles.stage}>{body}</div>
  );
}

const showOptions = [
  { value: "goal", icon: Target, label: "Goals" },
  { value: "task", icon: ListChecks, label: "Tasks" },
  { value: "knowledge", icon: BookOpen, label: "Knowledge" },
  { value: "file", icon: FileText, label: "Files" },
] as const;

const sortOptions = [
  { value: "new", icon: ArrowDownWideNarrow, label: "Newest first" },
  { value: "oldest", icon: ArrowUpNarrowWide, label: "Oldest first" },
  { value: "space", icon: Layers, label: "By space" },
] as const;

type WorkKind = (typeof showOptions)[number]["value"];

export interface RecentWorkItem {
  kind: WorkKind;
  title: string;
  taskKey?: string;
  space: string;
  age: string;
}

const recentWork: RecentWorkItem[] = [
  {
    kind: "task",
    taskKey: "T-41",
    title: "Refunds batch 3",
    space: "Customer research",
    age: "4 min",
  },
  {
    kind: "task",
    taskKey: "T-47",
    title: "Interview follow-up emails",
    space: "Customer research",
    age: "20 min",
  },
  {
    kind: "task",
    taskKey: "T-38",
    title: "Tidewater invoice",
    space: "Ops & support",
    age: "2 h",
  },
  {
    kind: "task",
    taskKey: "T-44",
    title: "Merge discount rules",
    space: "Crew launch",
    age: "3 h",
  },
  {
    kind: "task",
    taskKey: "T-48",
    title: "Book story review calls",
    space: "Customer research",
    age: "3 h",
  },
  {
    kind: "task",
    taskKey: "T-46",
    title: "Support macros",
    space: "Customer research",
    age: "6 h",
  },
  { kind: "goal", title: goalName, space: "Ops & support", age: "Nov 12" },
  {
    kind: "knowledge",
    title: "Refund policy",
    space: "Ops & support",
    age: "2 h",
  },
  {
    kind: "file",
    title: "tidewater-invoice-oct.pdf",
    space: "Ops & support",
    age: "2 h",
  },
];

function ageMinutes(age: string): number {
  const [amount, unit = ""] = age.split(" ");
  if (amount === "Nov") return (21 - Number(unit)) * 1440;

  const minutesPerUnit: Record<string, number> = { min: 1, h: 60, d: 1440 };
  return Number(amount) * (minutesPerUnit[unit] ?? 1);
}

export function ViewOptionsExample({
  work = recentWork,
}: {
  work?: readonly RecentWorkItem[];
}) {
  const [shown, setShown] = useState<WorkKind[]>(["goal", "task"]);
  const [sort, setSort] = useState("new");
  const showLabelId = useId();
  const sortLabelId = useId();
  const rows = work
    .filter(({ kind }) => shown.includes(kind))
    .sort((a, b) => {
      const bySpace = sort === "space" ? a.space.localeCompare(b.space) : 0;
      const byAge = ageMinutes(a.age) - ageMinutes(b.age);
      return bySpace || (sort === "oldest" ? -byAge : byAge);
    })
    .slice(0, 6);

  return (
    <div className={styles.stage}>
      <Menu defaultOpen presentation="popover">
        <Tray>
          <TrayHeader
            icon={Layers}
            heading={<h2>Recent work</h2>}
            actions={
              <MenuTrigger
                className={styles.display}
                render={<Button size="sm" leadingIcon={SlidersHorizontal} />}
              >
                Display
              </MenuTrigger>
            }
          />
          <Card size="tight">
            <ul className={styles.work} aria-live="polite">
              {rows.length === 0 && (
                <li className={styles.empty}>Nothing to show</li>
              )}
              {rows.map(({ title, kind, age, taskKey, space }) => {
                const glyph = showOptions.find(
                  (option) => option.value === kind,
                )?.icon;
                return (
                  <li key={taskKey ?? title} className={styles.workRow}>
                    <span className={styles.workIcon}>
                      {glyph && <Icon icon={glyph} />}
                    </span>
                    <span className={styles.workTitle}>
                      {taskKey && (
                        <span className={styles.taskKey}>{taskKey}</span>
                      )}
                      {title}
                    </span>
                    <Tag>{space}</Tag>
                    <span className={styles.age}>{age}</span>
                  </li>
                );
              })}
            </ul>
          </Card>
        </Tray>
        <MenuContent align="end" variant="view" aria-label="Display">
          <MenuGroup aria-labelledby={showLabelId}>
            <MenuGroupLabel id={showLabelId}>Show</MenuGroupLabel>
            {showOptions.map(({ value, icon, label }) => (
              <MenuCheckboxItem
                key={value}
                value={value}
                checked={shown.includes(value)}
                onCheckedChange={(checked) => {
                  setShown((current) =>
                    checked
                      ? [...current, value]
                      : current.filter((item) => item !== value),
                  );
                }}
              >
                <Icon icon={icon} />
                <span className={styles.label}>{label}</span>
                <MenuItemIndicator keepMounted />
              </MenuCheckboxItem>
            ))}
          </MenuGroup>
          <MenuRadioGroup
            aria-labelledby={sortLabelId}
            value={sort}
            onValueChange={setSort}
          >
            <MenuGroupLabel id={sortLabelId}>Sort</MenuGroupLabel>
            {sortOptions.map(({ value, icon, label }) => (
              <MenuRadioItem key={value} value={value}>
                <Icon icon={icon} />
                <span className={styles.label}>{label}</span>
                <MenuItemIndicator keepMounted />
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuContent>
      </Menu>
    </div>
  );
}
