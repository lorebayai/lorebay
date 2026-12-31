import { useState } from "react";
import type { KnowledgeFlag, KnowledgeHealthItem } from "../api/knowledge";
import {
  defaultOpenEntry,
  groupHealthItems,
  isFiveGroupFlag,
  type FiveGroupFlag,
} from "../views/spaces/knowledge/health/health-model";
import {
  HealthView,
  type HealthSelectedEntry,
} from "../views/spaces/knowledge/health/health-view";
import {
  entriesIn,
  entryAddress,
  levelsAt,
  syntheticRulesFolderId,
  type Entry,
  type Folder,
} from "../views/spaces/knowledge/library/model";
import type { SceneNavigation } from "../shell/route-navigation";
import { knowledgeSample } from "./knowledge";
import { requiredFixture } from "./required-fixture";

export type HealthStoryScenario =
  | "default"
  | "empty"
  | "all-unused"
  | "multi-flag"
  | "broken-links"
  | "same-party"
  | "folder"
  | "offline"
  | "viewer"
  | "long-names";

function pathOfEntry(tree: Folder, entry: Entry): string {
  const addr = entryAddress(tree, entry.id);
  const slug = entry.slug ?? entry.id;
  if (addr?.path.length) return [...addr.path, slug].join("/");
  return [...(entry.canonicalPath ?? []), slug].join("/");
}

function toHealthItem(
  tree: Folder,
  entry: Entry,
  flags: readonly KnowledgeFlag[],
  overrides?: Partial<KnowledgeHealthItem>,
): KnowledgeHealthItem {
  return {
    id: entry.id,
    key: entry.key ?? `K-${entry.id.slice(0, 6)}`,
    path: pathOfEntry(tree, entry),
    name: entry.name,
    short_link: entry.shortLink ?? null,
    rule: Boolean(entry.rule),
    version: entry.version ?? 2,
    changed_at: entry.changedAt ?? "2026-11-25T10:00:00.000Z",
    review_date: entry.reviewBy ?? null,
    marked_up_to_date: null,
    can_mark: true,
    agent_reads: { reads: 12, tasks: 4, days: 14 },
    flags: [...flags],
    ...overrides,
  };
}

export function buildHealthFixture(scenario: HealthStoryScenario): {
  tree: Folder;
  folders: { path: string; name: string }[];
  items: KnowledgeHealthItem[];
  initialFolder?: string;
  initialSelected?: { entryId: string; flag: FiveGroupFlag };
  role: "owner" | "admin" | "contributor" | "viewer";
  canWrite: boolean;
  loadError?: string;
} {
  const sample = knowledgeSample(
    scenario === "empty" ? "health-empty" : "health",
  );
  const tree = sample.root;
  const all = entriesIn(tree).filter((item) => !item.removed && !item.proposed);
  const folders = tree.folders
    .filter((folder) => folder.id !== syntheticRulesFolderId)
    .map((folder) => ({ path: folder.id, name: folder.name }));

  if (scenario === "empty") {
    return {
      tree,
      folders,
      items: [],
      role: "owner",
      canWrite: true,
    };
  }

  const find = (id: string) =>
    requiredFixture(
      all.find((item) => item.id === id) ?? all[0],
      `Knowledge entry fixture for ${id}`,
    );
  const press = find("press-contacts");
  const mail = requiredFixture(
    all.find(
      (item) =>
        item.id !== press.id &&
        (item.canonicalPath?.[0] === "launch" || item.id.includes("mail")),
    ) ?? all[1],
    "A second launch Knowledge entry",
  );
  const phoneSupport = find("phone-support-hours");
  const invoice = requiredFixture(
    all.find((item) => item.id === "invoice-fields") ?? all[3],
    "An invoice fields Knowledge entry",
  );
  const changedEntry = requiredFixture(
    all.find(
      (item) =>
        item.id !== press.id &&
        item.id !== mail.id &&
        item.id !== phoneSupport.id &&
        item.id !== invoice.id,
    ) ?? all[2],
    "A changed Knowledge entry",
  );
  const taglines = requiredFixture(
    all.find(
      (item) =>
        item.id !== press.id &&
        item.id !== mail.id &&
        item.id !== phoneSupport.id &&
        item.id !== invoice.id &&
        item.id !== changedEntry.id,
    ) ?? all[4],
    "A taglines Knowledge entry",
  );

  if (scenario === "all-unused") {
    return {
      tree,
      folders,
      items: [
        toHealthItem(tree, taglines, [
          { flag: "unused", label: "Not read in 90 days" },
        ]),
        toHealthItem(tree, invoice, [
          { flag: "unused", label: "Not read in 90 days" },
        ]),
      ],
      role: "owner",
      canWrite: true,
    };
  }

  if (scenario === "long-names") {
    const longName =
      "Quarterly international customer onboarding and regional phone support handoff checklist";
    return {
      tree,
      folders,
      items: [
        toHealthItem(tree, { ...press, name: longName }, [
          { flag: "broken_link", count: 2, label: "Broken links" },
        ]),
        toHealthItem(tree, phoneSupport, [
          { flag: "review_date_passed", label: "Check date passed" },
        ]),
      ],
      role: "owner",
      canWrite: true,
    };
  }

  const baseItems: KnowledgeHealthItem[] = [
    toHealthItem(tree, press, [
      { flag: "broken_link", count: 2, label: "Broken links" },
      ...(scenario === "multi-flag"
        ? ([
            { flag: "review_date_passed", label: "Check date passed" },
            { flag: "change_waiting", label: "Change waiting" },
          ] as KnowledgeFlag[])
        : []),
    ]),
    toHealthItem(tree, mail, [
      { flag: "broken_link", count: 1, label: "Broken links" },
    ]),
    toHealthItem(
      tree,
      phoneSupport,
      [{ flag: "review_date_passed", label: "Check date passed" }],
      {
        review_date: "2026-11-01",
        can_mark: scenario !== "same-party",
      },
    ),
    toHealthItem(tree, changedEntry, [
      {
        flag: "changed_since_marked_up_to_date",
        label: "Changed since the last check",
      },
    ]),
    toHealthItem(tree, invoice, [
      { flag: "orphaned", label: "Nothing links here" },
    ]),
    toHealthItem(tree, taglines, [
      { flag: "unused", label: "Not read in 90 days" },
    ]),
  ];

  const items = scenario === "broken-links" ? baseItems.slice(0, 2) : baseItems;

  return {
    tree,
    folders,
    items,
    initialFolder: scenario === "folder" ? "launch" : undefined,
    initialSelected:
      scenario === "same-party"
        ? { entryId: phoneSupport.id, flag: "review_date_passed" }
        : undefined,
    role:
      scenario === "viewer"
        ? "viewer"
        : scenario === "same-party"
          ? "contributor"
          : "owner",
    canWrite: scenario !== "viewer",
    loadError:
      scenario === "offline" ? "Couldn’t load more entries." : undefined,
  };
}

export function HealthStoryView({
  scenario = "default",
  phone = false,
  phoneDetail = false,
  navigation,
  namespace,
  spaceId,
  spaceSlug,
  webBase,
  onBack,
  onOpenEntry,
}: SceneNavigation & {
  scenario?: HealthStoryScenario;
  phone?: boolean;
  phoneDetail?: boolean;
  onBack: () => void;
  onOpenEntry: (entryId: string) => void;
}) {
  const initial = buildHealthFixture(scenario);
  const [items, setItems] = useState(initial.items);
  const [folder, setFolder] = useState<string | undefined>(
    initial.initialFolder,
  );
  const [receipt, setReceipt] = useState<
    { tone: "success" | "warning"; message: string } | undefined
  >();
  const filtered = folder
    ? items.filter((item) => item.path.split("/")[0] === folder)
    : items;
  const groups = groupHealthItems(filtered, initial.role);
  const defaultSel = initial.initialSelected ?? defaultOpenEntry(groups);
  const [selected, setSelected] = useState<
    { entryId: string; flag: FiveGroupFlag } | undefined
  >(phone && !phoneDetail ? undefined : defaultSel);

  const selectedItem = selected
    ? filtered.find((item) => item.id === selected.entryId)
    : undefined;
  const entryRecord = selectedItem
    ? entriesIn(initial.tree).find((item) => item.id === selectedItem.id)
    : undefined;
  const folderName = selectedItem
    ? levelsAt(initial.tree, selectedItem.path.split("/").slice(0, -1))
        .slice(1)
        .map((level) => level.name)
        .join(" / ")
    : "";
  const brokenFlagCount =
    selectedItem?.flags.find((f) => f.flag === "broken_link")?.count ?? 0;
  const brokenBody =
    brokenFlagCount > 0 && entryRecord
      ? brokenFlagCount === 1
        ? `${entryRecord.summary}\n\nSee [Launch timeline draft](entry:launch/timeline-draft).`
        : `${entryRecord.summary}\n\nSee [Press list 2025](entry:launch/press-list-2025) and [Studio photos](entry:brand/studio-photos).`
      : (entryRecord?.body ?? "");
  const openedEntry: HealthSelectedEntry | undefined = selectedItem
    ? {
        id: selectedItem.id,
        body: brokenBody,
        href: `/${namespace}/${spaceSlug}/knowledge/${selectedItem.path}`,
        editHref: `/${namespace}/${spaceSlug}/knowledge/${selectedItem.path}?edit=1`,
        waitingHref: selectedItem.flags.some((f) => f.flag === "change_waiting")
          ? `/${namespace}/${spaceSlug}/knowledge?view=review`
          : undefined,
        folderName,
        version: selectedItem.version,
        reviewDate: selectedItem.review_date ?? undefined,
      }
    : undefined;

  return (
    <HealthView
      namespace={namespace}
      spaceId={spaceId}
      spaceSlug={spaceSlug}
      navigation={navigation}
      webBase={webBase}
      items={filtered}
      folders={initial.folders}
      tree={initial.tree}
      phone={phone}
      role={initial.role}
      canWrite={initial.canWrite}
      folder={folder}
      loadError={initial.loadError}
      selected={selected}
      openedEntry={openedEntry}
      receipt={receipt}
      onSelect={(entryId, flag) => {
        setReceipt(undefined);
        setSelected({ entryId, flag });
      }}
      onCloseDetail={() => {
        setSelected(undefined);
      }}
      onFolderChange={(nextFolder) => {
        setReceipt(undefined);
        setFolder(nextFolder);
        const nextItems = nextFolder
          ? items.filter((item) => item.path.split("/")[0] === nextFolder)
          : items;
        setSelected(
          phone
            ? undefined
            : defaultOpenEntry(groupHealthItems(nextItems, initial.role)),
        );
      }}
      onBack={onBack}
      onOpenEntry={(entry) => {
        onOpenEntry(entry.id);
      }}
      onEditEntry={(entry) => {
        onOpenEntry(entry.id);
      }}
      onOpenWaiting={() => {
        onBack();
      }}
      onRetry={() => {
        setReceipt({ tone: "success", message: "Entries are up to date." });
      }}
      onMark={(targets) => {
        const ids = new Set(targets.map((item) => item.id));
        const refused = targets.some((target) => {
          const item = items.find((entry) => entry.id === target.id);
          return !item?.can_mark;
        });
        if (refused) {
          setReceipt({
            tone: "warning",
            message: "An owner or admin may mark this up to date.",
          });
          return;
        }
        const nextItems = items.flatMap((item) => {
          if (!ids.has(item.id)) return [item];
          const flags = item.flags.filter(
            (flag) =>
              flag.flag !== "review_date_passed" &&
              flag.flag !== "changed_since_marked_up_to_date",
          );
          return flags.some((flag) => isFiveGroupFlag(flag.flag))
            ? [{ ...item, flags }]
            : [];
        });
        setItems(nextItems);
        setReceipt({
          tone: "success",
          message:
            targets.length === 1
              ? "Marked 1 entry up to date."
              : `Marked ${String(targets.length)} entries up to date.`,
        });
        const nextFiltered = folder
          ? nextItems.filter((item) => item.path.split("/")[0] === folder)
          : nextItems;
        setSelected(
          phone
            ? undefined
            : defaultOpenEntry(groupHealthItems(nextFiltered, initial.role)),
        );
      }}
    />
  );
}
