import { ToolbarButton } from "@ui-sdk/react/toolbar";
import { BookOpen, Download, Ellipsis, Folder, Move } from "lucide-react";
import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type ReactNode,
} from "react";
import { Icon } from "../../icon";
import { Button } from "../../primitives/button";
import { Card } from "../../primitives/card";
import { Checkbox, CheckboxIndicator } from "../../primitives/checkbox";
import { StateChip } from "../../primitives/state-chip";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuTrigger,
} from "../../primitives/menu";
import {
  createToaster,
  Toast,
  ToastClose,
  ToastRegion,
  ToastTitle,
} from "../../primitives/toast";
import { Tray, TrayHeader } from "../../primitives/tray";
import { BulkActionBar } from "./bulk-action-bar";
import styles from "./bulk-action-bar-stories.module.css";

export type ReviewEntry = {
  id: string;
  name: string;
  path: string;
  status: "To review" | "Stale" | "Draft" | "Current";
  due?: string;
};

const entries: ReviewEntry[] = [
  {
    id: "refund",
    name: "Refund policy",
    path: "Policies",
    status: "To review",
  },
  {
    id: "holds",
    name: "Vendor holds",
    path: "Policies",
    status: "Stale",
    due: "Nov 8",
  },
  {
    id: "onboarding",
    name: "Interviewer checklist",
    path: "Onboarding",
    status: "Stale",
    due: "Nov 14",
  },
  {
    id: "partial",
    name: "Partial refunds",
    path: "Policies › Refunds",
    status: "Draft",
  },
  {
    id: "returns",
    name: "Returns window",
    path: "Policies",
    status: "Current",
  },
  {
    id: "escalations",
    name: "Escalations",
    path: "Policies",
    status: "Current",
  },
];
const folders = ["Policies", "Onboarding", "Support"];

function useFeedback() {
  const [notify] = useState(() => createToaster());
  useEffect(
    () => () => {
      notify.dismiss();
    },
    [notify],
  );
  return notify;
}

function Feedback({ notify }: { notify: ReturnType<typeof useFeedback> }) {
  return (
    <ToastRegion toaster={notify}>
      {() => (
        <Toast>
          <ToastTitle />
          <ToastClose />
        </Toast>
      )}
    </ToastRegion>
  );
}

function ExampleRow({
  name,
  selected,
  onToggle,
  children,
  phone,
  product,
}: {
  name: string;
  selected: boolean;
  onToggle: (checked: boolean) => void;
  children: ReactNode;
  phone?: boolean;
  product?: boolean;
}) {
  const Tag = product ? "div" : "label";
  return (
    <Tag
      className={styles.row}
      data-selected={selected ? "" : undefined}
      data-phone={phone ? "" : undefined}
    >
      <Checkbox
        checked={selected}
        onCheckedChange={(checked) => {
          onToggle(checked === true);
        }}
        aria-label={`Select ${name}`}
      >
        <CheckboxIndicator />
      </Checkbox>
      {children}
    </Tag>
  );
}

function setChecked(
  current: ReadonlySet<string>,
  id: string,
  checked: boolean,
) {
  const selection = new Set(current);
  if (checked) selection.add(id);
  else selection.delete(id);
  return selection;
}

function clearOnEscape(event: KeyboardEvent, clear: () => void) {
  if (event.key !== "Escape" || event.defaultPrevented) return;
  const target = event.target;
  if (target instanceof Element && target.closest('[role="menu"]')) return;
  event.preventDefault();
  clear();
}

function focusSelection(container: HTMLElement | null, checked = true) {
  container
    ?.querySelector<HTMLElement>(
      checked ? '[role="checkbox"][aria-checked="true"]' : '[role="checkbox"]',
    )
    ?.focus({ preventScroll: true });
}

export function DockedExample({
  initial = "selected",
  source = entries,
  selectedIds = ["holds", "onboarding"],
  availableFolders = folders,
  spaceName = "Customer research",
  renderEntry,
}: {
  initial?: "selected" | "none" | "marked";
  source?: readonly ReviewEntry[];
  selectedIds?: readonly string[];
  availableFolders?: readonly string[];
  spaceName?: string;
  renderEntry?: (entry: ReviewEntry) => ReactNode;
}) {
  const [selected, setSelected] = useState(
    () => new Set(initial === "selected" ? selectedIds : []),
  );
  const [marked, setMarked] = useState(() =>
    initial === "marked" ? source.filter(({ due }) => due) : [],
  );
  const [rows, setRows] = useState(() =>
    source.map((entry) =>
      initial === "marked" && entry.due
        ? { ...entry, status: "Current" as const, due: undefined }
        : entry,
    ),
  );
  const notify = useFeedback();
  const list = useRef<HTMLDivElement>(null);
  const undoButton = useRef<HTMLButtonElement>(null);
  const [expireMark, setExpireMark] = useState(false);
  const count = selected.size;

  useLayoutEffect(() => {
    if (expireMark && marked.length)
      undoButton.current?.focus({ preventScroll: true });
  }, [expireMark, marked]);

  useEffect(() => {
    if (!expireMark || !marked.length) return;
    const timer = window.setTimeout(() => {
      if (document.activeElement === undoButton.current)
        focusSelection(list.current, false);
      setMarked([]);
    }, 6000);
    return () => {
      window.clearTimeout(timer);
    };
  }, [expireMark, marked]);

  function mark() {
    setMarked(rows.filter(({ id }) => selected.has(id)));
    setRows(
      rows.map((entry) =>
        selected.has(entry.id)
          ? { ...entry, status: "Current", due: undefined }
          : entry,
      ),
    );
    setSelected(new Set());
    setExpireMark(true);
  }

  function undo() {
    setRows(rows.map((row) => marked.find(({ id }) => id === row.id) ?? row));
    setMarked([]);
    focusSelection(list.current, false);
    notify("Undone");
  }

  function clear() {
    focusSelection(list.current);
    setSelected(new Set());
  }

  return (
    <div className={styles.dockedExample}>
      <p className={styles.path}>{spaceName} › Knowledge health</p>
      <Tray>
        <TrayHeader icon={BookOpen} heading={<h2>Knowledge health</h2>} />
        <Card
          size="tight"
          className={styles.sheet}
          onKeyDown={(event) => {
            if (count) clearOnEscape(event, clear);
          }}
        >
          <div role="group" aria-label="Entries" ref={list}>
            {rows.map((entry) => (
              <ExampleRow
                key={entry.id}
                name={entry.name}
                selected={selected.has(entry.id)}
                product={Boolean(renderEntry)}
                onToggle={(checked) => {
                  setSelected((current) =>
                    setChecked(current, entry.id, checked),
                  );
                  setMarked([]);
                }}
              >
                {renderEntry ? (
                  renderEntry(entry)
                ) : (
                  <>
                    <span className={styles.rowText}>
                      <span className={styles.name}>{entry.name}</span>
                      <span className={styles.details}>
                        <span>Knowledge › {entry.path}</span>
                        {entry.due && (
                          <span>Review date passed · {entry.due}</span>
                        )}
                      </span>
                    </span>
                    <StateChip
                      className={styles.state}
                      tone={
                        entry.status === "Current"
                          ? "on"
                          : entry.status === "To review"
                            ? "info"
                            : "neutral"
                      }
                      appearance={
                        entry.status === "Draft" ? "draft" : "default"
                      }
                    >
                      {entry.status}
                    </StateChip>
                  </>
                )}
              </ExampleRow>
            ))}
          </div>
          <BulkActionBar
            selectedCount={count}
            completion={
              marked.length
                ? `Marked ${String(marked.length)} up to date`
                : undefined
            }
            actions={
              marked.length ? (
                <ToolbarButton
                  render={<Button variant="ghost" size="sm" ref={undoButton} />}
                  onClick={undo}
                >
                  Undo
                </ToolbarButton>
              ) : (
                <>
                  <ToolbarButton
                    render={<Button variant="primary" />}
                    onClick={mark}
                  >
                    Mark {count} up to date
                  </ToolbarButton>
                  <Menu
                    onAction={(path) => {
                      setRows(
                        rows.map((entry) =>
                          selected.has(entry.id) ? { ...entry, path } : entry,
                        ),
                      );
                      notify(`Moved ${String(count)} to ${path}`);
                    }}
                  >
                    <ToolbarButton render={<MenuTrigger render={<Button />} />}>
                      Move…
                    </ToolbarButton>
                    <MenuContent aria-label="Move to" align="end">
                      <MenuGroup>
                        <MenuGroupLabel>Move to</MenuGroupLabel>
                        {availableFolders.map((folder) => (
                          <MenuItem key={folder} value={folder}>
                            <Icon icon={Folder} />
                            {folder}
                          </MenuItem>
                        ))}
                      </MenuGroup>
                    </MenuContent>
                  </Menu>
                  <ToolbarButton
                    render={<Button variant="ghost" />}
                    onClick={clear}
                  >
                    Cancel
                  </ToolbarButton>
                </>
              )
            }
          />
        </Card>
      </Tray>
      <Feedback notify={notify} />
    </div>
  );
}

export type SelectionFile = {
  name: string;
  size: string;
  by: string;
  age: string;
  kind: string;
};

const exampleFiles: SelectionFile[] = [
  {
    name: "tidewater-invoice-oct.pdf",
    kind: "PDF",
    size: "184 KB",
    by: "Scout",
    age: "2 h",
  },
  {
    name: "Q4-forecast.xlsx",
    kind: "Sheet",
    size: "1.2 MB",
    by: "Dana Brooks",
    age: "1 d",
  },
  {
    name: "crew-launch-preview.key",
    kind: "Keynote",
    size: "38 MB",
    by: "Miles Carter",
    age: "3 d",
  },
  {
    name: "pricing-sheet.csv",
    kind: "CSV",
    size: "22 KB",
    by: "Quill",
    age: "3 h",
  },
  {
    name: "refund-policy.md",
    kind: "Markdown",
    size: "6 KB",
    by: "Harbor",
    age: "2 h",
  },
  {
    name: "rowanfield-logo.png",
    kind: "Image",
    size: "48 KB",
    by: "Alex Novak",
    age: "Nov 2",
  },
];

export function FilesExample({
  files = exampleFiles,
  none = false,
  long = false,
  renderFile,
}: {
  files?: readonly SelectionFile[];
  none?: boolean;
  long?: boolean;
  renderFile?: (file: SelectionFile) => ReactNode;
}) {
  const [selected, setSelected] = useState(
    () =>
      new Set(
        none
          ? []
          : files
              .filter((_, i) => i === 0 || i === 1 || i === 3)
              .map(({ name }) => name),
      ),
  );
  const notify = useFeedback();
  const count = selected.size;
  const allSelected = count === files.length;
  const disabled = count === 0;

  const rows = (
    <div role="group" aria-label="Files" className={styles.files}>
      {files.map((file) => {
        const name =
          long && file === files[0]
            ? "Müller GmbH – October across-all-business-units-invoice-reconciliation.pdf"
            : file.name;
        return (
          <ExampleRow
            key={file.name}
            name={name}
            selected={selected.has(file.name)}
            phone
            product={Boolean(renderFile)}
            onToggle={(checked) => {
              setSelected((current) => setChecked(current, file.name, checked));
            }}
          >
            {renderFile ? (
              renderFile(file)
            ) : (
              <>
                <span className={styles.rowText}>
                  <span className={styles.name}>{name}</span>
                  <span className={styles.details}>
                    {file.size} · {file.by} · {file.age}
                  </span>
                </span>
              </>
            )}
          </ExampleRow>
        );
      })}
    </div>
  );

  const actions = (
    <>
      <ToolbarButton
        disabled={disabled}
        aria-label="Download"
        render={<Button variant="ghost" leadingIcon={Download} />}
        onClick={() => {
          notify(`Downloading ${String(count)} files`);
        }}
      >
        <span data-bulk-label>Download</span>
      </ToolbarButton>
      <ToolbarButton
        disabled={disabled}
        aria-label="Move"
        render={<Button variant="ghost" leadingIcon={Move} />}
        onClick={() => {
          notify(`Ready to move ${String(count)} files`);
        }}
      >
        <span data-bulk-label>Move</span>
      </ToolbarButton>
      <Menu
        onAction={(action) => {
          notify(
            action === "Copy links"
              ? `Copied ${String(count)} links`
              : `Ready to share ${String(count)} files`,
          );
        }}
      >
        <ToolbarButton
          disabled={disabled}
          render={
            <MenuTrigger
              render={
                <Button variant="ghost" leadingIcon={Ellipsis}>
                  More
                </Button>
              }
            />
          }
        />
        <MenuContent aria-label="More actions" align="end">
          <MenuItem value="Copy links">Copy links</MenuItem>
          <MenuItem value="Share…">Share…</MenuItem>
        </MenuContent>
      </Menu>
    </>
  );

  return (
    <div className={styles.phoneExample}>
      <p className={styles.path}>Phone, select mode</p>
      <div className={styles.phoneFrame}>
        <BulkActionBar
          variant="phone"
          selectedCount={count}
          allSelected={allSelected}
          onCancel={() => {
            setSelected(new Set());
          }}
          onToggleAll={() => {
            setSelected(
              new Set(allSelected ? [] : files.map(({ name }) => name)),
            );
          }}
          actions={actions}
        >
          {rows}
        </BulkActionBar>
      </div>
      <Feedback notify={notify} />
    </div>
  );
}
