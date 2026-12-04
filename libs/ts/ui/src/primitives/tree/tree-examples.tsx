import { BookOpen, Folder } from "lucide-react";
import { useState, type ReactNode } from "react";
import { Card } from "../card";
import { Delayed } from "../delayed";
import { Skeleton } from "../skeleton";
import { Tray, TrayHeader } from "../tray";
import { Tree, TreeDrillIn, TreeNodes, type TreeNode } from "./tree";
import styles from "./tree-stories.module.css";

const longName =
  "Partner refunds for invoiced EU orders across payment periods";
const emptyText = "No entries yet";

function entry(value: string, label: string, end?: ReactNode): TreeNode {
  return { value, label, icon: BookOpen, end };
}

function folder(
  value: string,
  label: string,
  count: number | string,
  children: readonly TreeNode[],
): TreeNode {
  return { value, label, icon: Folder, count, children };
}

export type TreeExampleState =
  "default" | "worst" | "empty" | "loading" | "disabled";

function makeNodes(state: TreeExampleState, stale: ReactNode): TreeNode[] {
  const refunds = entry("refund-caps", "Refund caps");
  const standardRefunds = folder("refunds", "Refunds", 3, [
    refunds,
    entry("partial-refunds", "Partial refunds"),
    entry("chargebacks", "Chargebacks"),
  ]);
  const nestedRefunds = folder("refunds", "Refunds", 3, [
    folder("eu-orders", "EU orders", 2, [
      folder("invoiced", "Invoiced", 2, [
        folder("long-name", longName, 2, [
          entry("eu-caps", "Refund caps for EU invoices"),
          entry("credit-notes", "Credit notes", stale),
        ]),
      ]),
    ]),
    refunds,
  ]);
  if (state === "empty") return [folder("policies", "Policies", 0, [])];

  return [
    folder("policies", "Policies", state === "worst" ? "1,284" : 7, [
      state === "worst" ? nestedRefunds : standardRefunds,
      entry("refund-policy", "Refund policy"),
      entry("returns-window", "Returns window"),
      entry("escalations", "Escalations"),
      entry("vendor-holds", "Vendor holds", stale),
    ]),
    folder("onboarding", "Onboarding", 3, [
      entry("onboarding-checklist", "Interviewer checklist", stale),
      entry("partner-kit-notes", "Crew launch preview notes"),
      entry("welcome-email", "Welcome email"),
    ]),
    {
      ...folder("support", "Support", 2, [
        entry("support-macros", "Support macros"),
        entry("tone-of-voice", "Tone of voice"),
      ]),
      disabled: state === "disabled" || undefined,
    },
  ];
}

function findPath(
  nodes: readonly TreeNode[],
  value: string | null,
): readonly TreeNode[] {
  for (const node of nodes) {
    if (node.value === value) return [node];
    if (node.children) {
      const path = findPath(node.children, value);
      if (path.length > 0) return [node, ...path];
    }
  }
  return [];
}

const openFolders = ["policies", "refunds"];
const loadingWidths = [120, 92, 140, 80, 110, 100];

export function TreeExample({
  state = "default",
  narrow = false,
  source,
  rootContext = { label: "Customer research", href: "#research" },
  stale,
  renderBreadcrumb,
}: {
  state?: TreeExampleState;
  narrow?: boolean;
  source?: readonly TreeNode[];
  rootContext?: { label: string; href: string };
  stale: ReactNode;
  renderBreadcrumb?: (
    trail: readonly { label: string; href: string }[],
  ) => ReactNode;
}) {
  const nodes = source ?? makeNodes(state, stale);
  const expanded =
    state === "worst"
      ? [...openFolders, "eu-orders", "invoiced", "long-name"]
      : openFolders;
  const [selected, setSelected] = useState<string | null>(
    state === "worst"
      ? "long-name"
      : state === "empty" || state === "loading"
        ? null
        : "refund-caps",
  );
  const trail = [
    rootContext,
    { label: "Knowledge", href: "#knowledge" },
    ...findPath(nodes, selected).map(({ value, label }) => ({
      label,
      href: `#${value}`,
    })),
  ];

  return (
    <Tray className={narrow ? styles.narrow : styles.tray} id="research">
      <TrayHeader icon={BookOpen} heading={<h2 id="knowledge">Knowledge</h2>} />
      <Card className={styles.card} size="tight">
        {!narrow && renderBreadcrumb?.(trail)}
        {state === "loading" ? (
          <div
            role="status"
            aria-label="Loading folders"
            className={styles.loading}
          >
            <Delayed>
              {loadingWidths.map((width, index) => (
                <div
                  key={width}
                  className={styles.skeletonRow}
                  data-indented={index % 3 === 1 || undefined}
                >
                  <Skeleton style={{ width }} />
                </div>
              ))}
            </Delayed>
          </div>
        ) : (
          <Tree
            aria-label="Knowledge folders"
            value={selected}
            onValueChange={setSelected}
            defaultExpanded={expanded}
          >
            <TreeNodes nodes={nodes} empty={emptyText} />
          </Tree>
        )}
      </Card>
    </Tray>
  );
}

export function DrillInExample({
  path = ["policies"],
  source,
  stale,
  chromeBefore,
  chromeAfter,
}: {
  path?: readonly string[];
  source?: readonly TreeNode[];
  stale: ReactNode;
  chromeBefore?: ReactNode;
  chromeAfter?: ReactNode;
}) {
  const [selected, setSelected] = useState("refund-caps");
  return (
    <div
      className={styles.phone}
      data-tree-phone=""
      data-standalone={(!chromeBefore && !chromeAfter) || undefined}
    >
      {chromeBefore}
      <TreeDrillIn
        className={styles.drill}
        rootLabel="Knowledge"
        nodes={source ?? makeNodes("default", stale)}
        defaultPath={path}
        selected={selected}
        onSelect={setSelected}
        empty={emptyText}
      />
      {chromeAfter}
    </div>
  );
}
