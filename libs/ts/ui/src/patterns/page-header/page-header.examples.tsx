import { useShortcut } from "@ui-sdk/react/shortcuts";
import { BellOff, Copy, Ellipsis, Link, Pin, Search, X } from "lucide-react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { IconButton } from "../../primitives/icon-button";
import { Input } from "../../primitives/input";
import { Kbd } from "../../primitives/kbd";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuSeparator,
  MenuTrigger,
} from "../../primitives/menu";
import { StateChip, type StateChipTone } from "../../primitives/state-chip";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import styles from "./page-header-stories.module.css";
import { PageHeader } from "./page-header";

type RecordState = "demo" | "worst" | "viewer" | "loading";

export function RecordExample({
  state = "demo",
  task = { key: "T-41", title: "Refunds batch 3" },
  metadata = "Harbor for Miles · Customer research · updated 4 min ago",
  metadataLeading,
  status = <StateChip tone="info">Working</StateChip>,
  open,
}: {
  state?: RecordState;
  task?: { key: string; title: string };
  metadata?: ReactNode;
  metadataLeading?: ReactNode;
  status?: ReactNode;
  open?: "popover" | "sheet";
}) {
  const [copied, setCopied] = useState(false);
  const [announcement, setAnnouncement] = useState("");
  const [compact, setCompact] = useState(open === "sheet");
  const record = useRef<HTMLElement>(null);
  useEffect(() => {
    const element = record.current;
    if (element == null) return;
    const observeCompactWidth = new ResizeObserver(([entry]) => {
      if (entry) setCompact(entry.contentRect.width <= 520);
    });
    observeCompactWidth.observe(element);
    return () => {
      observeCompactWidth.disconnect();
    };
  }, []);
  useEffect(() => {
    if (!copied) return;
    const timer = window.setTimeout(() => {
      setCopied(false);
    }, 1600);
    return () => {
      window.clearTimeout(timer);
    };
  }, [copied]);

  const copyLink = () => {
    setCopied(true);
    setAnnouncement("Link copied");
  };
  const viewer = state === "viewer";
  return (
    <main className={styles.specimen}>
      <PageHeader
        ref={record}
        recordKey={task.key}
        status={status}
        title={
          state === "worst"
            ? "Reconcile October refunds for Tidewater Print and three partner accounts in the EU"
            : task.title
        }
        metadata={metadata}
        metadataLeading={metadataLeading}
        loading={state === "loading"}
        actions={
          <Button leadingIcon={Link} onClick={copyLink}>
            {copied ? "Copied" : "Copy link"}
          </Button>
        }
        compactActions={
          <Menu
            defaultOpen={open != null}
            presentation={open}
            onAction={(value) => {
              if (value === "Copy link") copyLink();
              else
                setAnnouncement(value.replace("…", "") + ": done in the demo");
            }}
          >
            <MenuTrigger
              render={<IconButton icon={Ellipsis} label="More actions" />}
            />
            <MenuContent align="end" className={styles.storyMenu}>
              {(viewer || compact) && (
                <MenuItem value="Copy link">
                  <Icon icon={Link} /> Copy link
                </MenuItem>
              )}
              {!viewer && (
                <MenuItem value="Pin to Home">
                  <Icon icon={Pin} /> Pin to Home
                </MenuItem>
              )}
              <MenuItem value="Copy short link">
                <Icon icon={Copy} />
                Copy short link
                <span className={styles.shortLink}>
                  lorebay.example.com/t/9kd3mx2q
                </span>
                {!viewer && (
                  <Kbd className={styles.menuHint} label="Command Shift C">
                    ⌘⇧C
                  </Kbd>
                )}
              </MenuItem>
              {!viewer && (
                <>
                  <MenuItem value="Mute this task">
                    <Icon icon={BellOff} /> Mute this task
                  </MenuItem>
                  <MenuSeparator />
                  <MenuItem variant="danger" value="Cancel task…">
                    <Icon icon={X} /> Cancel task…
                  </MenuItem>
                </>
              )}
            </MenuContent>
          </Menu>
        }
      />
      <VisuallyHidden role="status">{announcement}</VisuallyHidden>
    </main>
  );
}

const presetItems = [
  { value: "waiting", label: "1 waiting on people", states: ["Waiting"] },
  { value: "failed", label: "2 failed or quiet", states: ["Failed", "Quiet"] },
  { value: "returned", label: "1 returned", states: ["Returned"] },
  { value: "working", label: "2 working", states: ["Working"] },
];

const taskRows = [
  [
    "T-41",
    "Refunds batch 3",
    "Working",
    "Harbor",
    "Matched 18 of 24 orders",
    "4 min",
  ],
  [
    "T-29",
    "Crew launch preview",
    "Failed",
    "Harbor",
    "Can't open crew-launch-preview.key",
    "1 d",
  ],
  ["T-46", "Support macros", "Quiet", "Tide", "", "6 h"],
  [
    "T-47",
    "Interview follow-up emails",
    "Working",
    "Harbor",
    "Sent 9 of 14",
    "20 min",
  ],
  [
    "T-48",
    "Book story review calls",
    "Waiting",
    "Harbor",
    "Which customers go first?",
    "3 h",
  ],
  ["T-49", "Refunds batch 4", "Planned", "Harbor", "Starts after T-41", ""],
  ["T-50", "Partner FAQ", "Done", "Tide", "Answered 12 questions", "1 d"],
  [
    "T-51",
    "Refund email macros",
    "Returned",
    "Harbor",
    "Miles returned v1: check answer 9 against the cap",
    "5 h",
  ],
] as const;

const rowStatus = {
  Working: ["Working", "info"],
  Failed: ["Failed", "off"],
  Quiet: ["Quiet for 6 h", "neutral"],
  Waiting: ["Waiting on Miles", "info"],
  Planned: ["Planned", "neutral"],
  Done: ["Done", "on"],
  Returned: ["Returned", "risk"],
} as const satisfies Record<
  (typeof taskRows)[number][2],
  readonly [string, StateChipTone]
>;

export function ListExample({
  initialPreset = null,
}: {
  initialPreset?: string | null;
}) {
  const [preset, setPreset] = useState<string | null>(initialPreset);
  const search = useRef<HTMLInputElement>(null);
  const area = useRef<HTMLElement>(null);
  const withinExample = () =>
    area.current?.matches(":hover") ||
    area.current?.contains(document.activeElement) ||
    false;
  const focusSearch = () => search.current?.focus();
  useShortcut("/", focusSearch, {
    when: withinExample,
    description: "Search tasks",
  });
  useShortcut("mod+k", focusSearch, {
    when: withinExample,
    description: "Search tasks",
  });
  const selected = presetItems.find((item) => item.value === preset);
  return (
    <main ref={area} className={styles.specimen}>
      <PageHeader
        variant="list"
        title="Tasks"
        actions={
          <Button leadingIcon={Copy}>Copy a prompt for your agent</Button>
        }
        presets={{
          label: "Show",
          items: presetItems,
          value: preset,
          onValueChange: setPreset,
        }}
        toolbar={
          <label className={styles.search}>
            <VisuallyHidden>Search tasks</VisuallyHidden>
            <Icon icon={Search} />
            <Input
              ref={search}
              type="search"
              placeholder="Search tasks"
              autoComplete="off"
              enterKeyHint="search"
              aria-keyshortcuts="/ Control+K Meta+K"
            />
            <Kbd aria-hidden="true">/</Kbd>
          </label>
        }
      />
      <VisuallyHidden role="status">
        {selected ? "Showing " + selected.label : "Showing all 8 tasks"}
      </VisuallyHidden>
      <ul className={styles.exampleRows} aria-label="Tasks">
        {taskRows
          .filter(([, , state]) => !selected || selected.states.includes(state))
          .map(([key, title, state, agent, update, age]) => {
            const [label, tone] = rowStatus[state];
            return (
              <li key={key}>
                <StateChip className={styles.rowChip} tone={tone}>
                  {label}
                </StateChip>
                <div className={styles.rowMain}>
                  <span className={styles.rowTitle}>
                    <code>{key}</code> {title}
                  </span>
                  <span className={styles.rowUpdate}>
                    {agent}
                    {update && " · " + update}
                  </span>
                </div>
                <span className={styles.rowAge}>{age}</span>
              </li>
            );
          })}
      </ul>
    </main>
  );
}
