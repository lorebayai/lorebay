"use client";

import { useState, type ReactNode } from "react";
import { formats } from "@lorebay/ui/format";
import type { PinnedRecord } from "@lorebay/ui/pinned";
import { SidePanel } from "@lorebay/ui/side-panel";
import { world } from "@lorebay/ui/story-data";
import { sharedFrame } from "./frame";
import { SampleAppFrame } from "./frame-search";
import {
  FilesListView,
  type FilesHitGroup,
  type FilesListItem,
  type FilesListViewProps,
} from "../views/spaces/files/files-page/files-list-view";

const sampleSpace = world.spaces.find(({ id }) => id === "crew") ?? {
  id: "crew",
  name: "Crew launch",
};
const sampleAgent = world.agents.find(({ id }) => id === "quill") ?? {
  id: "quill",
  name: "Quill",
};
const samplePerson = world.people.find(({ id }) => id === "dana") ?? {
  id: "dana",
  name: "Dana",
};
const sampleReporter = world.people.find(
  ({ id }) => id !== samplePerson.id,
) ?? {
  id: "sam",
  name: "Sam",
};

const baseItems: readonly FilesListItem[] = [
  {
    id: "file-1",
    title: "Q4 customer onboarding checklist and rollout notes",
    age: "12m",
    toReview: true,
    warnings: [],
    facts: [
      `T-12 · ${sampleSpace.name}`,
      sampleAgent.name,
      "240 KB",
      "Document",
    ],
    cover: {
      kind: "document",
      excerpt: ["Onboarding milestones", "Owner checklist"],
    },
  },
  {
    id: "file-2",
    title: "Budget update sheet",
    age: "2h",
    toReview: true,
    warnings: ["Not scanned for secrets"],
    facts: [`T-14 · ${sampleSpace.name}`, "1.2 MB", "Spreadsheet"],
    cover: { kind: "sheet" },
  },
  {
    id: "file-reported-link",
    title: "Restricted design review doc",
    age: "4d",
    cantOpen: {
      text: `${sampleReporter.name} can’t open this · Nov 18`,
    },
    warnings: [],
    facts: [`T-16 · ${sampleSpace.name}`, samplePerson.name, "Link"],
    cover: { kind: "link", monogram: "R" },
  },
  {
    id: "file-3",
    title: "Launch deck",
    age: "1d",
    warnings: [],
    facts: [`T-15 · ${sampleSpace.name}`, sampleAgent.name, "4.8 MB", "Slides"],
    cover: { kind: "deck" },
  },
  {
    id: "file-4",
    title: "Quarterly FAQ draft",
    age: "3d",
    warnings: [],
    facts: [
      `T-18 · ${sampleSpace.name}`,
      sampleAgent.name,
      "82 KB",
      "Document",
    ],
    cover: { kind: "pdf" },
  },
  {
    id: "file-5",
    title: "Partner briefing link",
    age: "5d",
    warnings: [],
    facts: [`T-19 · ${sampleSpace.name}`, samplePerson.name, "Link"],
    cover: { kind: "link", monogram: "P" },
  },
  {
    id: "file-6",
    title: "Support handoff notes",
    age: "1w",
    warnings: ["Not scanned for secrets", "work declined"],
    facts: [
      `T-20 · ${sampleSpace.name}`,
      sampleAgent.name,
      "48 KB",
      "Document",
    ],
    cover: { kind: "document" },
  },
];

const sampleHits: readonly FilesHitGroup[] = [
  {
    taskId: "task-12",
    key: "T-12",
    title: "Onboarding rollout",
    files: [
      {
        id: "file-1",
        title: "Q4 customer onboarding checklist and rollout notes",
        version: 2,
        place: "in the file text",
        snippet:
          "Confirm renewal dates before sending the final rollout packet.",
        searchedLabel: `Searched the first ${formats("en").decimalSize(1_000_000)}`,
        warnings: [],
        cover: { kind: "document" },
      },
    ],
  },
  {
    taskId: "task-15",
    key: "T-15",
    title: "Launch slides",
    files: [
      {
        id: "file-3",
        title: "Launch deck",
        version: 1,
        place: "in the description",
        snippet: "Covers rollout timing and customer support ownership.",
        warnings: ["Not scanned for secrets"],
        cover: { kind: "deck" },
      },
      {
        id: "file-reported-link",
        title: "Restricted design review doc",
        place: "in the link title",
        snippet: "External review notes for the launch checklist.",
        cantOpen: {
          text: `${sampleReporter.name} can’t open this · Nov 18`,
        },
        warnings: [],
        cover: { kind: "link", monogram: "R" },
      },
    ],
  },
];

const samplePins: readonly PinnedRecord[] = baseItems.map((item) =>
  item.cover.kind === "link"
    ? {
        id: `pin-${item.id}`,
        kind: "link" as const,
        access: "open" as const,
        title: item.title,
        source: "Partner portal",
        href: `#${item.id}`,
        space: { id: sampleSpace.id, name: sampleSpace.name },
      }
    : {
        id: `pin-${item.id}`,
        kind: "file" as const,
        access: "open" as const,
        title: item.title,
        href: `#${item.id}`,
        space: { id: sampleSpace.id, name: sampleSpace.name },
        preview: { kind: "cover", file: item.cover },
      },
);

export type FilesListStoryState =
  | "grid"
  | "grid-open-search"
  | "with-pins"
  | "active-filters"
  | "list"
  | "search-hits"
  | "no-match"
  | "search-failed"
  | "empty-tasks"
  | "empty-connect";

export function FilesListStory({
  state = "grid",
  phone = false,
  initialTask,
  opened,
}: {
  state?: FilesListStoryState;
  phone?: boolean;
  initialTask?: string;
  opened?: { content: ReactNode; onClose: () => void };
}) {
  const [mode, setMode] = useState<"grid" | "list">(
    state === "list" ? "list" : "grid",
  );
  const [search, setSearch] = useState(
    state === "search-hits" || state === "no-match" || state === "search-failed"
      ? "rollout"
      : "",
  );
  const [showFacts, setShowFacts] = useState(false);
  const [activeTask, setActiveTask] = useState<string | undefined>(initialTask);

  const manyItems: FilesListItem[] =
    activeTask === "T-19"
      ? [
          {
            id: "file-crew-faq",
            title: "Crew FAQ",
            age: "2h",
            warnings: [],
            facts: [`T-19 · ${sampleSpace.name}`, sampleAgent.name, "Document"],
            cover: { kind: "document" },
          },
        ]
      : state === "grid-open-search" || state === "with-pins"
        ? Array.from({ length: 22 }, (_, index) => {
            const base = baseItems[index % baseItems.length];
            if (!base) {
              return {
                id: `file-${String(index)}`,
                title: "File",
                age: "1d",
                warnings: [],
                facts: [],
                cover: { kind: "document" as const },
              };
            }
            return {
              ...base,
              id: `${base.id}-${String(index)}`,
              toReview: index === 0 ? true : undefined,
            };
          })
        : [...baseItems];

  const items = manyItems.map((item) => ({
    ...item,
    facts: showFacts ? item.facts : [],
    onOpen: () => {},
  }));

  const baseProps: FilesListViewProps = {
    spaceId: sampleSpace.id,
    phone,
    mode,
    searchValue: search,
    searchOpenByDefault:
      state === "grid-open-search" ||
      state === "with-pins" ||
      state === "active-filters" ||
      state === "search-hits" ||
      state === "no-match" ||
      state === "search-failed",
    showSearchControl: state !== "empty-tasks" && state !== "empty-connect",
    showFilterControl:
      state === "grid-open-search" ||
      state === "with-pins" ||
      state === "active-filters" ||
      state === "search-hits",
    activeTask,
    onToggleTask: (taskId) => {
      setActiveTask((prev) => (prev === taskId ? undefined : taskId));
    },
    pinned:
      state === "with-pins"
        ? {
            records: samplePins,
            onRetry: () => {},
          }
        : undefined,
    activeFilters:
      state === "active-filters"
        ? [
            {
              id: "task",
              label: "Task: T-12 · Onboarding rollout",
              onRemove: () => {},
            },
            {
              id: "name",
              label: "File: F-1",
              onRemove: () => {},
            },
          ]
        : undefined,
    onSearchChange: setSearch,
    taskChoices: [
      { value: "task-12", label: "T-12 · Onboarding rollout" },
      { value: "task-15", label: "T-15 · Launch slides" },
    ],
    onSelectTask: () => {},
    display:
      state === "empty-tasks" ||
      state === "empty-connect" ||
      state === "search-failed"
        ? undefined
        : state === "search-hits"
          ? {
              sorts: {
                options: [
                  { id: "best", label: "Best match" },
                  { id: "newest", label: "Newest" },
                ],
                value: "best",
                onChange: () => {},
              },
              changed: false,
              onReset: () => {},
            }
          : {
              views: phone
                ? undefined
                : {
                    options: [
                      { id: "grid", label: "Grid" },
                      { id: "list", label: "List" },
                    ],
                    value: mode,
                    onChange: (value) => {
                      setMode(value === "list" ? "list" : "grid");
                    },
                  },
              facts: [
                { id: "task", label: "Task it came from", shown: showFacts },
                { id: "agent", label: "Agent", shown: showFacts },
                { id: "size", label: "Size", shown: showFacts },
                { id: "kind", label: "Kind", shown: showFacts },
              ],
              onFactChange: (_id, shown) => {
                setShowFacts(shown);
              },
              changed: mode !== "grid" || showFacts,
              onReset: () => {
                setMode("grid");
                setShowFacts(false);
              },
            },
  };

  const view =
    state === "search-hits" ? (
      <FilesListView
        {...baseProps}
        hitGroups={sampleHits}
        matchCounts={[
          { taskId: "task-12", key: "T-12", count: 1 },
          { taskId: "task-15", key: "T-15", count: 2 },
        ]}
        paging={{ rangeLabel: "1–3", canPrev: false, canNext: false }}
      />
    ) : state === "no-match" ? (
      <FilesListView
        {...baseProps}
        empty={{
          kind: "query",
          query: search || "rollout",
          actionLabel: "Clear search",
          onAction: () => {
            setSearch("");
          },
        }}
      />
    ) : state === "search-failed" ? (
      <FilesListView
        {...baseProps}
        empty={{
          kind: "error",
          actionLabel: "Load again",
          onAction: () => {},
        }}
      />
    ) : state === "empty-tasks" ? (
      <FilesListView
        {...baseProps}
        empty={{
          kind: "space",
          actionLabel: "See the tasks",
          actionHref: "#tasks",
        }}
      />
    ) : state === "empty-connect" ? (
      <FilesListView
        {...baseProps}
        empty={{
          kind: "space",
          actionLabel: "Connect your AI",
          actionHref: "#connect",
          copyPrompt: () => {},
        }}
      />
    ) : (
      <FilesListView {...baseProps} items={items} />
    );

  return (
    <SampleAppFrame
      {...sharedFrame}
      area="spaces"
      spaceId={sampleSpace.id}
      section="files"
      hideDesktopHeader
      spacePageLayout
      scrollPhoneWorkspace
      singleKeyShortcuts
      onSingleKeyShortcutsChange={() => {}}
      breadcrumb={{
        ancestors: [{ label: sampleSpace.name, href: "#space" }],
        current: "Files",
      }}
      onNavigate={() => {}}
      onSignOut={() => {}}
    >
      {opened ? (
        <SidePanel
          pinned
          open
          label="File"
          onOpenChange={opened.onClose}
          list={view}
        >
          {opened.content}
        </SidePanel>
      ) : (
        view
      )}
    </SampleAppFrame>
  );
}
