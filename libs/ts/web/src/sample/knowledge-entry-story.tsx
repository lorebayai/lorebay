"use client";

import { useTranslations } from "#translator";
import { formats, useFormats } from "@lorebay/ui/format";
import { FrameWebBase } from "../shell/app-frame";
import { useSampleCopy } from "./frame-search";
import { sampleNavigation } from "./frame";
import { matchRoute, routePath } from "../routes";

import { proposalPinRefusals } from "./story-pins";
import {
  SpaceStoryDestination,
  SpaceStoryLinks,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStorySession,
  roomTaskRecords,
} from "./space-story-route";
import { arranged, widget } from "./space-overview-data";
import {
  colleaguePin,
  storyPinReader,
  useStoryRecordPin,
  useStoryPins,
  withStoryPins,
} from "./story-pin-controls";
import { knowledgePin } from "./story-pin-records";
import { ConfirmDialogPresence } from "../shell/confirm-dialog-presence";

import {
  contentWritable,
  currentSpaceAccess,
  framePerson,
  initialMemberState,
  spaceLead,
  useMemberSession,
  type MemberSession,
  type SpaceAccess,
} from "./space-access";
import {
  crewRequestDelta,
  knowledgeAskerKey,
  recordCrewReview,
  withdrawCrewReview,
} from "./crew-request-session";
import { useSpaceMenu } from "./space-menu";

import type { FileViewRecord } from "../views/spaces/files/file-view/file-record";
import { requiredFixture } from "./required-fixture";
import {
  EntryConfirmation,
  EntryEditorActions,
  EntryEditorPage,
  EntryHistory,
  EditorWaitingBand,
  type EntryDialog,
  type EntryHistoryDialog,
  type EntryVersion,
} from "../views/spaces/knowledge/editor/entry-workflow";
import { TakeBackDialog } from "../views/spaces/requests/take-back-dialog";
import {
  hasDraftChanges,
  newEntryDraft,
  rebaseDraft,
  ruleImpact,
  sameEntryPath,
  seedDraft,
  slugifyKnowledgeSegment,
  type Draft,
  type EntryParts,
} from "../views/spaces/knowledge/editor/entry-draft";
import { KnowledgeView } from "../views/spaces/knowledge/library/knowledge-view";
import {
  entriesIn,
  entryAddress,
  knowledgeFolderOptions,
  knowledgeHref,
  knowledgeLinks,
  levelsAt,
  type Entry,
  type Folder,
  type Location,
  type Waiting,
} from "../views/spaces/knowledge/library/model";
import { searchSample } from "./knowledge-search";
import { ReviewView } from "../views/spaces/knowledge/review/review-view";
import {
  changeRevision,
  decisionFor,
  folderLabel,
  reversalApplies,
  type Decisions,
  type ReviewChange,
  type ReviewEntryIntent,
  type ReviewProposal,
} from "../views/spaces/knowledge/review/review-model";
import { DirectoryStory } from "./directory-story";
import { SampleAppFrame } from "./frame-search";
import { AddressStateView } from "../shell/not-found/address-state-view";
import { Notice } from "@lorebay/ui/notice";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import { world } from "@lorebay/ui/story-data";
import {
  cloneElement,
  useContext,
  useEffect,
  useLayoutEffect,
  useEffectEvent,
  useId,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactElement,
  type SetStateAction,
} from "react";
import { FileViewStory } from "./file-view-story";
import {
  useFileSession,
  type AttachmentFileSession,
} from "./space-file-session";
import { fileFixtures } from "./space-files";
import { sampleFileAddress } from "./file-address";
import { useLinkedGoalFindings } from "./goal-findings";
import { adjustTaskWaiting, sharedFrame, spaceReaderFrame } from "./frame";
import {
  incomingEntryLinks,
  knowledgeDate,
  knowledgeSample,
  projectLibrary,
  reviewFixture,
  sampleKnowledgeCopy,
  sampleKnowledgeAliasExists,
  type LinkedKnowledgeLibrary,
} from "./knowledge";
import { orgPath } from "./spaces";

const libraryPublishers = new WeakMap<Folder, string>();

const conflictStates = [
  "changed-since-opened",
  "changed-moved",
  "changed-title-summary",
  "changed-kind",
  "changed-body-summary",
  "changed-long",
];
const editorStates = new Set([
  "editor",
  "editor-dirty",
  "rule-ticked",
  "rules-limit",
  "secret-removed",
  ...conflictStates,
  "publish",
  "propose",
  "proposal",
  "new-entry",
]);
const historyStates = new Set([
  "history",
  "history-earlier",
  "history-provenance",
  "relayed-approval",
  "removed-entry",
  "restore-taken",
  "reversing-proposal",
  "contributor-restore",
  "erase-version",
]);
const ruleStates = new Set([
  "rule",
  "review-rule",
  "rule-confirm",
  "rule-viewer",
  "rule-own",
  "rule-sent",
  "erase-proposal",
]);
const historyRelayed = new Set([
  "relayed-approval",
  "reversing-proposal",
  "history-earlier",
]);
const removedStates = new Set([
  "removed-entry",
  "restore-taken",
  "contributor-restore",
]);
const contextLine = "\n\nCheck Billing before quoting a renewal date.";
const laterBillingNote = "\n\nFind your next charge under Billing.";
const ownLine = "\n\nAsk the launch lead before you promise a larger team.";
const newerSummary = "Who Crew fits, and when to move a team to Fleet.";

/** The newer version each conflict state finds. */
function newerVersion(state: string, base: Draft): EntryParts {
  const path = base.path ?? "";
  const latest: EntryParts = {
    path,
    folder: base.folder,
    name: base.name,
    summary: base.summary,
    body: base.body,
    rule: Boolean(base.rule),
  };
  switch (state) {
    case "changed-moved":
      return {
        ...latest,
        path: `support/${path.split("/").at(-1) ?? ""}`,
        folder: "Support",
        folderPath: ["support"],
      };
    case "changed-title-summary":
      return {
        ...latest,
        name: `${base.name} and team size`,
        summary: newerSummary,
      };
    case "changed-kind":
      return { ...latest, rule: !latest.rule };
    case "changed-body-summary":
      return {
        ...latest,
        summary: newerSummary,
        body: base.body + contextLine,
      };
    case "changed-long":
      return {
        ...latest,
        body: [
          "Read this before you answer a Crew customer.",
          base.body,
          "## Before you promise",
          "Confirm the team size with the account owner.",
          "Check which support hours the team has today.",
          "## Handing over",
          "Name the next person, and what you already told the customer.",
          "Link the thread, so nobody asks the same question again.",
        ].join("\n\n"),
      };
    default:
      return { ...latest, body: base.body + contextLine };
  }
}
const space = routePath("space", { namespace: "rowanfield", space: "crew" });
const fileHref = space + "/files/rowanfield-logo";
const who = world.me.name;
const today = "Nov 25";
const startProposal = (state: string) =>
  state === "review-crew"
    ? "focused"
    : state === "rule-confirm"
      ? "rule-approval"
      : state === "rule-own"
        ? "review-own"
        : "review-rule";

function entryFixture(
  state: string,

  entryId?: string,
  linkedRoot?: Folder,
) {
  const shape = ruleStates.has(state)
    ? "rule"
    : state === "contents" || state === "review-crew"
      ? "entry"
      : state === "broken-links"
        ? "broken"
        : state === "worst-case"
          ? "worst"
          : state === "review-date" || state === "contributor-up-to-date"
            ? "overdue"
            : "reference";
  const { root: tree, initial } = knowledgeSample(shape);
  const pendingPartner = state === "proposal-file-pin";
  const partnerAttachment = {
    name: "partner-terms.pdf",
    href: space + "/files/partner-pricing-terms",
    by: "Ana Silva",
    date: today,
  };
  const partner = {
    id: "partner-pricing",
    name: "Partner pricing",
    summary: "Who approves Crew discounts for partners.",
    body: "Send discounts for Crew partners to the pricing lead before quoting a rate.",
    proposed: true,
    waitingChanges: 1,
    changeWaiting: true,
    attachments: [partnerAttachment],
    dailyReads: [],
  };
  const root =
    linkedRoot ??
    (pendingPartner
      ? replaceInTree(tree, partner, "Pricing", true)
      : undefined) ??
    (state === "restore-taken"
      ? {
          ...tree,
          folders: tree.folders.map((folder) =>
            folder.id !== "pricing"
              ? folder
              : {
                  ...folder,
                  entries: [
                    ...folder.entries,
                    {
                      id: "annual-billing-current",
                      name: "Annual billing",
                      summary: "Current guidance on invoices and renewals.",
                      body: "Use Billing to confirm the next payment date.",
                      dailyReads: [],
                    },
                  ],
                },
          ),
        }
      : tree);
  const addressed =
    entryId || pendingPartner
      ? entryAddress(root, entryId ?? partner.id)
      : undefined;
  const resolved = addressed ?? initial;
  const item = requiredFixture(
    entriesIn(root).find(({ id }) => id === resolved.entryId) ??
      entriesIn(tree).find(({ id }) => id === initial.entryId),
    "Knowledge entry",
  );
  return {
    root,
    entry: item,
    location: resolved,
    missingEntry: entryId !== undefined && !addressed,
    rules: state === "rules-limit" ? 99 : 72,
  };
}

function versionFacts({
  slug,
  changedAt,
  fresh,
  flag,
  approver,
  writtenBy,
  markedUpToDateBy,
  putBack,
  removed,
}: Entry) {
  return {
    slug,
    changedAt,
    fresh,
    flag,
    approver,
    writtenBy,
    markedUpToDateBy,
    putBack,
    removed,
  };
}

type RecordedVersion = EntryVersion &
  (
    | { kind: "erased"; draft?: never; facts?: never; relayApproval?: never }
    | {
        kind: Exclude<EntryVersion["kind"], "erased">;
        draft: Draft;
        facts: ReturnType<typeof versionFacts>;
        relayApproval?: Entry["approver"];
      }
  );

function bodyChange(before: string, after: string) {
  let prefix = 0;
  while (
    prefix < before.length &&
    prefix < after.length &&
    before[prefix] === after[prefix]
  )
    prefix += 1;
  let suffix = 0;
  while (
    suffix < before.length - prefix &&
    suffix < after.length - prefix &&
    before.at(-1 - suffix) === after.at(-1 - suffix)
  )
    suffix += 1;
  if (before.length === prefix + suffix && before.length) {
    if (prefix) prefix = Math.max(0, before.lastIndexOf("\n", prefix - 2) + 1);
    else
      suffix = Math.max(
        0,
        suffix - (before.indexOf("\n") + 1 || before.length),
      );
  }
  return {
    before: before.slice(prefix, before.length - suffix),
    after: after.slice(prefix, after.length - suffix),
  };
}

function ruleLength(root: Folder) {
  return entriesIn(root).reduce(
    (length, entry) =>
      entry.rule && !entry.removed && !entry.proposed
        ? length + Array.from(entry.body).length
        : length,
    0,
  );
}

const initialPublishedVersion = 2;

function writerOf({ writtenBy }: Entry): EntryVersion["writer"] {
  return (
    writtenBy && {
      name: writtenBy.name,
      forWhom: writtenBy.forWhom?.name,
    }
  );
}

function versionsFor(
  entry: Entry,
  folder: string,
  state: string,

  scopedMetadata = false,
): RecordedVersion[] {
  const current = seedDraft(entry, folder);
  const facts = { ...versionFacts(entry), removed: undefined };
  if (scopedMetadata) {
    const author = entry.writtenBy;
    return [
      {
        n: 1,
        draft: current,
        facts,
        kind: "written",
        person: author?.name ?? "",
        date: author?.date ?? "",
      },
    ];
  }
  const relayed = historyRelayed.has(state);
  const prior = {
    ...current,
    body: current.body.replace(/\n\n##[^#]*(?=$)/u, "") || current.body,
  };
  const date = entry.approver?.date ?? "Nov 20";
  const dana =
    world.people.find((person) => person.id === "dana")?.name ?? "Dana Brooks";
  if (state === "history-provenance") {
    return [
      {
        n: 3,
        draft: prior,
        facts: {
          ...facts,
          writtenBy: { name: dana, initials: "DB", date: "Nov 18" },
          putBack: { change: "restored", name: dana, date: today },
          changedAt: knowledgeDate,
        },
        kind: "restored",
        from: 1,
        person: dana,
        date: today,
      },
      {
        n: 2,
        draft: current,
        facts: { ...facts, approver: undefined },
        kind: "written",
        takenBack: { version: 2, person: who },
        mayTakeBack: false,
        writer: writerOf(entry),
        person: who,
        date,
      },
      {
        n: 1,
        draft: prior,
        facts: {
          ...facts,
          approver: undefined,
          writtenBy: { name: dana, initials: "DB", date: "Nov 18" },
          markedUpToDateBy: undefined,
          changedAt: "2026-11-18",
          fresh: undefined,
        },
        kind: "written",
        person: dana,
        date: "Nov 18",
      },
    ];
  }
  const relayApproval = relayed
    ? {
        name: "Lark",
        initials: "L",
        harness: "ChatGPT",
        forWhom: { name: who, initials: world.me.initial },
        date,
        isoDate: entry.approver?.isoDate,
      }
    : undefined;
  const versions: RecordedVersion[] = [
    {
      n: initialPublishedVersion,
      draft: current,
      facts,
      relayApproval,
      kind: "approved",
      mayTakeBack: relayed,
      writer: writerOf(entry),
      channel: relayed
        ? {
            code: "chat_relay",
            values: { agent: "Lark", vendor: "ChatGPT" },
            words: "in chat, relayed by Lark (ChatGPT)",
          }
        : { code: "web", values: {}, words: "on the web" },
      relayedBy: relayApproval?.name,
      reply: relayed ? "Yes, approve this change." : undefined,
      person: relayApproval?.forWhom.name ?? entry.approver?.name ?? who,
      date,
    },
    {
      n: 1,
      draft: prior,
      facts: {
        ...facts,
        approver: undefined,
        writtenBy: { name: "Dana Brooks", initials: "DB", date: "Nov 18" },
        markedUpToDateBy: undefined,
        changedAt: "2026-11-18",
        fresh: undefined,
      },
      kind: "written",
      person: "Dana Brooks",
      date: "Nov 18",
    },
  ];
  if (state === "reversing-proposal" || state === "history-earlier")
    versions.unshift({
      n: 3,
      draft: {
        ...current,
        body: current.body + laterBillingNote,
      },
      facts: {
        ...facts,
        approver: undefined,
        writtenBy: { name: "Dana Brooks", initials: "DB", date: today },
        markedUpToDateBy: undefined,
        changedAt: knowledgeDate,
        fresh: undefined,
      },
      kind: "written",
      person: "Dana Brooks",
      date: today,
    });
  if (removedStates.has(state))
    versions.unshift({
      n: 3,
      draft: current,
      facts: versionFacts(entry),
      kind: "removed",
      person: who,
      date: today,
    });
  return versions;
}

type Attachment = NonNullable<Entry["attachments"]>[number];

function entryAttachments(
  { attachments = [], attachmentFile }: Draft,
  href: string,
  attachedBy: string,
): Entry["attachments"] {
  const added = attachmentFile && {
    name: attachmentFile.name,
    href,
    by: attachedBy,
    date: today,
  };
  const files = added ? [...attachments, added] : attachments;
  return files.length ? files : undefined;
}

function attachmentRecord(
  { href, name, by, date }: Attachment,
  file?: File,
): FileViewRecord {
  return {
    id: href.split("/").at(-1) ?? name,
    href,
    title: name,
    filename: name,
    kind: "Attachment",
    attached: true,
    preview: "unsupported",
    versions: [
      {
        number: 1,
        basis: 1,
        date,
        size: file ? `${(file.size / 1024).toFixed(1)} KB` : "",
        author: { name: by },
      },
    ],
  };
}

function withEntryFacts(folder: Folder, entry: Entry): Folder {
  return {
    ...folder,
    entries: folder.entries.map((item) =>
      item.id === entry.id
        ? { ...entry, canonicalPath: item.canonicalPath }
        : item,
    ),
    folders: folder.folders.map((child) => withEntryFacts(child, entry)),
  };
}

function entryFolderPath(root: Folder, folderName: string) {
  const place = knowledgeFolderOptions(root, formats("en").compare).find(
    ({ label }) => label === folderName,
  )?.path;
  return place ?? [slugifyKnowledgeSegment(folderName)];
}

function replaceInTree(
  root: Folder,
  entry: Entry,
  folderName: string,
  creating = false,
): Folder {
  const path = entryFolderPath(root, folderName);
  const updated: Entry = { ...entry, canonicalPath: undefined };
  function visit(folder: Folder, depth: number, followsPath: boolean): Folder {
    const contains = followsPath && depth === path.length;
    const nextId = path[depth];
    const children = folder.folders.map((child) =>
      visit(child, depth + 1, followsPath && child.id === nextId),
    );
    if (
      followsPath &&
      !contains &&
      nextId &&
      !children.some(({ id }) => id === nextId)
    ) {
      children.push({
        id: nextId,
        name: folderName,
        hue: folder.hue,
        folders: [],
        entries: [updated],
      });
    }
    const entries = folder.entries.filter(({ id }) => id !== entry.id);
    if (contains) entries.push(updated);
    return { ...folder, entries, folders: children };
  }
  if (
    !creating &&
    entry.rule &&
    entryAddress(root, entry.id)?.path.length === 0 &&
    folderName === root.name
  ) {
    return {
      ...root,
      entries: root.entries.map((item) =>
        item.id === entry.id ? updated : item,
      ),
    };
  }
  return visit(root, 0, true);
}

function stripEntry(root: Folder, id: string): Folder {
  return {
    ...root,
    entries: root.entries.filter((entry) => entry.id !== id),
    folders: root.folders.map((folder) => stripEntry(folder, id)),
  };
}

function KnowledgeRecordStory({
  state,

  phone = false,
  handoff,
  entryId,
  entryNotice,
  linkedLibrary: suppliedLibrary,
  routedFiles,
}: {
  state: string;

  phone?: boolean;
  entryId?: string;
  entryNotice?: React.ReactNode;
  linkedLibrary?: LinkedKnowledgeLibrary;
  routedFiles?: AttachmentFileSession;
  handoff?: {
    access: SpaceAccess;
    session: MemberSession;
    frame: Pick<
      React.ComponentProps<typeof SampleAppFrame>,
      "spaces" | "counts"
    >;
    onBack: () => void;
  };
}) {
  const t = useTranslations();
  const format = useFormats();
  const formId = useId();
  const webBase = useContext(FrameWebBase);
  const routeSpace = suppliedLibrary?.space;
  const spaceId = routeSpace?.id ?? "crew";
  const spaceName = routeSpace?.name ?? "Crew launch";
  const spaceHref = routeSpace?.href ?? space;
  const home = spaceHref + "/knowledge";
  const scopedMetadata = spaceId !== "crew";
  const routedFrame = useRoutedSpaceFrame();
  const pinJourney = state === "proposal-file-pin";
  const pinSession = useSpaceStorySession();
  const [pinDestination, navigateStory] = useSpaceStoryNavigation(home);

  const contributorFixture = [
    "propose",
    "proposal",
    "contributor-restore",
    "contributor-up-to-date",
    "rule-sent",
  ].includes(state);
  const viewerFixture = state === "viewer" || state === "rule-viewer";
  const spaceArchived = state === "erase-archived";
  const [edge, setEdge] = useState(
    state === "offline" || handoff?.access.availability === "offline"
      ? "offline"
      : state === "read-only" ||
          state === "erase-held" ||
          spaceArchived ||
          handoff?.access.availability === "read-only"
        ? "readonly"
        : state === "loading"
          ? "busy"
          : undefined,
  );
  const ownSession = useMemberSession();
  const memberSession = handoff?.session ?? ownSession;
  const access: SpaceAccess =
    (routeSpace && handoff?.access) ??
    currentSpaceAccess(
      {
        id: handoff?.access.id ?? (viewerFixture ? "dana" : "elena"),
        role:
          handoff?.access.role ??
          (viewerFixture
            ? "Viewer"
            : contributorFixture
              ? "Contributor"
              : state === "erase-admin"
                ? "Admin"
                : "Owner"),
        availability:
          edge === "offline"
            ? "offline"
            : edge === "readonly"
              ? "read-only"
              : "ready",
      },
      memberSession,
    );
  const viewer = access.role === "Viewer";
  const contributor = access.role === "Contributor";
  const admin = access.role === "Admin";
  const writable = contentWritable(access) && edge !== "busy";
  const canEdit = !viewer;
  const hasEraseAuthority = access.role === "Owner";
  const canErase = hasEraseAuthority && edge !== "offline";
  const knowledgeKey = `${access.id}:${spaceId}`;
  const liveLinkedRoot = routeSpace
    ? pinSession.knowledge[knowledgeKey]
    : undefined;
  const [publishedLinkedRoot, setPublishedLinkedRoot] =
    useState(liveLinkedRoot);
  const incomingRoot =
    liveLinkedRoot &&
    liveLinkedRoot !== publishedLinkedRoot &&
    libraryPublishers.get(liveLinkedRoot) !== formId
      ? liveLinkedRoot
      : undefined;
  const linkedLibrary =
    suppliedLibrary ??
    (pinJourney
      ? {
          root: pinSession.knowledge[knowledgeKey],
          onChange: (root: Folder) => {
            pinSession.setKnowledge((previous) => ({
              ...previous,
              [knowledgeKey]: root,
            }));
          },
        }
      : undefined);
  const [fixture] = useState(() =>
    entryFixture(state, entryId, linkedLibrary?.root),
  );
  const noAddress =
    state === "not-found" || state === "no-access" || fixture.missingEntry;
  const unavailable = noAddress;
  const [active, setActive] = useState((): Entry => ({
    ...fixture.entry,
    ...(removedStates.has(state) && { removed: { name: who, date: today } }),
    ...(state === "provenance" && {
      markedUpToDateBy: { name: who, date: "Nov 22" },
    }),
    ...(state === "restored-entry" && {
      putBack: {
        change: "restored" as const,
        name:
          world.people.find((person) => person.id === "dana")?.name ??
          "Dana Brooks",
        date: today,
      },
    }),
    ...(state === "attachment" && {
      attachments: [
        {
          name: "Rowanfield logo",
          href: fileHref,
          by: "Alex Novak",
          date: "Nov 2",
        },
      ],
    }),
  }));
  const [root, setRoot] = useState<Folder>(() =>
    noAddress
      ? stripEntry(fixture.root, fixture.entry.id)
      : withEntryFacts(
          fixture.root,
          state === "reversing-proposal" || state === "history-earlier"
            ? {
                ...active,
                body: active.body + laterBillingNote,
                approver: undefined,
                writtenBy: { name: "Dana Brooks", initials: "DB", date: today },
                changedAt: knowledgeDate,
                fresh: undefined,
              }
            : active,
        ),
  );
  const [location, setLocation] = useState<Location>(fixture.location);
  const folderOptions = knowledgeFolderOptions(root, format.compare);
  const selectedFolder = (path: readonly string[]) =>
    folderLabel(folderOptions, path) ?? root.name;
  const folderOf = (id: string) =>
    selectedFolder(entryAddress(root, id)?.path ?? []);
  const [revisions, setRevisions] = useState<
    Partial<Record<string, RecordedVersion[]>>
  >(() => ({
    [active.id]: versionsFor(
      active,
      folderOf(active.id),
      state,

      scopedMetadata,
    ),
  }));
  const savedVersions = revisions[active.id] ?? [];
  function setVersions(
    update: SetStateAction<RecordedVersion[]>,
    entryId = active.id,
  ) {
    setRevisions((previous) => ({
      ...previous,
      [entryId]:
        typeof update === "function" ? update(previous[entryId] ?? []) : update,
    }));
  }
  const [selected, setSelected] = useState(
    () =>
      (state === "erase-version" ||
      state === "reversing-proposal" ||
      state === "history-earlier"
        ? savedVersions[1]
        : savedVersions[0]
      )?.n ?? 1,
  );
  const [mode, setMode] = useState(
    handoff && (!writable || !spaceLead(access))
      ? "read"
      : editorStates.has(state)
        ? "edit"
        : historyStates.has(state)
          ? "history"
          : [
                "review-rule",
                "rule-confirm",
                "review-crew",
                "erase-proposal",
              ].includes(state)
            ? "review"
            : "read",
  );
  const [creating, setCreating] = useState(state === "new-entry");
  const savedDraft =
    savedVersions.find(({ draft }) => Boolean(draft))?.draft ??
    seedDraft(active, folderOf(active.id));
  const [draft, setDraft] = useState<Draft>(() =>
    creating
      ? { ...newEntryDraft, name: "Crew plan limits for annual billing" }
      : {
          ...savedDraft,
          rule:
            state === "rule-ticked" ||
            state === "rules-limit" ||
            savedDraft.rule,
          body: ["publish", "proposal", "editor-dirty"].includes(state)
            ? savedDraft.body + contextLine
            : conflictStates.includes(state)
              ? savedDraft.body + ownLine
              : savedDraft.body,
        },
  );
  const [query, setQuery] = useState(
    state === "search" ? "billing" : state === "search-empty" ? "refund" : "",
  );
  const [erasePreviewGeneration, setErasePreviewGeneration] = useState(0);
  const erasePreviewStory = state.startsWith("erase-preview-");
  const [dialog, setDialog] = useState<EntryDialog | undefined>(() => {
    if (state === "erase-held" || erasePreviewStory || spaceArchived)
      return "erase";
    if (state === "proposal") return "publish";
    if (state === "contributor-restore" || state === "restore-taken")
      return "restore";
    if (
      state === "remove" ||
      state === "publish" ||
      state === "erase" ||
      state === "erase-version" ||
      state === "erase-proposal"
    )
      return state;
  });
  const [takeBackEffects, setTakeBackEffects] = useState<
    { version: RecordedVersion; effects: string[] } | undefined
  >();
  const [info, setInfo] = useState<{ title: string; text: string }>();
  const [receipt, setReceipt] = useState<
    string | { entryId: string; proposalId: string; changeId: string }
  >();
  const [shortcut, setShortcut] = useState(true);
  const [archived, setArchived] = useState(false);
  const [backAtSpaces, setBackAtSpaces] = useState(false);
  const [reviewPane, setReviewPane] = useState<HTMLElement | null>(null);
  const [localDecision, setDecision] = useState<Decisions>(() =>
    state === "erase-proposal"
      ? { "entry-rule-change": { kind: "declined", reason: "Not needed" } }
      : {},
  );
  const crewRequests = !scopedMetadata
    ? memberSession.state?.crewRequests
    : undefined;
  const reviewTransfer = crewRequests?.transfers["R-34"];
  const decision = useMemo(
    () => ({ ...localDecision, ...crewRequests?.review }),
    [localDecision, crewRequests?.review],
  );
  const [proposalState, setProposalState] = useState(() =>
    startProposal(state),
  );
  const [proposals, setProposals] = useState<ReviewProposal[]>(() => {
    if (!pinJourney) return [];
    const waiting = reviewFixture("review-new").queue.find(
      ({ id }) => id === "R-48",
    );
    if (!waiting) return [];
    return [
      {
        ...waiting,
        agent: "Ana Silva",
        sponsor: "Dana Brooks",
        harness: undefined,
      },
    ];
  });
  const [authorRevisions, setAuthorRevisions] = useState<
    Record<string, number>
  >({});
  const [proposalDrafts, setProposalDrafts] = useState(
    new Map<
      string,
      {
        draft: Draft;
        base: number;
        version: number;
        original?: Draft;
        restoring: boolean;
        relay?: "reversal" | "reopened";
      }
    >([
      ...(state === "proposal-file-pin" && fixture.entry.attachments
        ? ([
            [
              "r48-new",
              {
                draft: seedDraft(fixture.entry, "Pricing"),
                base: 0,
                version: 1,
                restoring: false,
              },
            ],
          ] as const)
        : []),
    ]),
  );
  const [appliedChanges, setAppliedChanges] = useState(new Set<string>());
  const nextProposalNumber = useRef(55);
  const [erasedProposals, setErasedProposals] = useState<ReadonlySet<string>>(
    new Set(),
  );
  const [withdrawnChanges, setWithdrawnChanges] = useState(new Set<string>());
  const [editingReversal, setEditingReversal] = useState<ReviewEntryIntent>();
  function submitProposal(proposal: ReviewProposal) {
    setProposals((previous) => [proposal, ...previous]);
  }
  function nextProposalId() {
    const used = new Set([...review.queue, ...proposals].map(({ id }) => id));
    let n = nextProposalNumber.current;
    while (n === 56 || n === 97 || used.has(`R-${String(n)}`)) n += 1;
    nextProposalNumber.current = n + 1;
    return `R-${String(n)}`;
  }
  const [attachmentFiles, setAttachmentFiles] = useState<
    Partial<Record<string, File>>
  >({});
  const [openedAttachment, setOpenedAttachment] = useState<Attachment>();
  const ownedFiles = useFileSession();
  const fileSession =
    routedFiles ?? (pinJourney ? pinSession.fileSession : ownedFiles);
  function attachmentPinId(href: string) {
    return (
      fileSession.records[href]?.id ??
      world.files.find((file) => sampleFileAddress(file) === href)?.id ??
      href.split("/").at(-1) ??
      href
    );
  }
  const linkedFindings = useLinkedGoalFindings();
  const pins = useStoryPins();
  const [initialRuleLength] = useState(() => ruleLength(root));
  const frameViewer = framePerson(access.id);
  const frame = {
    ...sharedFrame,
    ...(routeSpace && routedFrame),
  };
  const addressBlocked = unavailable || archived;
  const spaceMenu = useSpaceMenu({
    phone,
    spaceId,
    spaceName,

    access,
    session: memberSession,
    visible:
      !scopedMetadata && !addressBlocked && edge !== "busy" && !spaceArchived,
    navigate: (href) => {
      navigateStory(href);
    },
  });
  const reviewSource = reviewFixture(
    scopedMetadata ? "review-empty" : proposalState,
  );
  const fixtureReview = {
    ...reviewSource,
    queue: reviewSource.queue
      .filter(({ id }) => !handoff || id === "R-34")
      .map((proposal): ReviewProposal =>
        proposal.id === "R-34" && reviewTransfer
          ? {
              ...proposal,
              group: reviewTransfer.id === access.id ? "you" : "also",
            }
          : proposal,
      ),
  };
  const reviewingRule =
    ruleStates.has(state) && active.rule && active.id === fixture.entry.id;
  const proposedRule: ReviewProposal | undefined = reviewingRule
    ? {
        id: "R-97",
        title: active.name,
        folder: folderOf(active.id),
        age: "3 h",
        hours: 3,
        agent: state === "rule-own" ? "Lark" : "Quill",
        harness: state === "rule-own" ? "ChatGPT" : "Codex",
        sponsor: state === "rule-own" ? who : "Priya Nair",
        rationale:
          "Keep the words in customer materials aligned with the approved plan sheet.",
        group: "you",
        condition: state === "rule-own" ? "own-party" : undefined,
        leftToAdmin: state === "rule-own",
        changes: [
          {
            id: "entry-rule-change",
            kind: "edit",
            title: `Update ${active.name}`,
            entryId: active.id,
            before: savedDraft.body,
            after:
              savedDraft.body +
              "\n\nUse only the plan names shown on the approved plan sheet.",
            placement: `Stays in ${savedDraft.folder}.`,
            effects: [],
          },
        ],
      }
    : undefined;
  const review = proposedRule
    ? { ...fixtureReview, queue: [proposedRule], initial: proposedRule.id }
    : fixtureReview;
  const authorEntries = entriesIn(root);
  function revalidate(change: ReviewChange) {
    const saved = proposalDrafts.get(change.id);
    if (saved?.relay === "reversal") return change;
    if (
      change.stale ||
      decisionFor(change, decision) ||
      (authorRevisions[change.entryId] ?? 0) === (saved?.base ?? 0)
    )
      return change;
    const target = authorEntries.find(({ id }) => id === change.entryId);
    if (!target || (target.removed && !saved?.restoring))
      return { ...change, stale: true, staleReason: "removed" as const };
    const current = seedDraft(target, folderOf(target.id));
    const original = saved?.original;
    if (saved && original) {
      const fields = [
        "name",
        "summary",
        "body",
        "rule",
        "reviewBy",
        "folder",
        "attachments",
      ] as const;
      if (
        fields.every(
          (field) =>
            saved.draft[field] === original[field] ||
            current[field] === original[field],
        )
      ) {
        return current.body !== change.before &&
          saved.draft.body === original.body
          ? {
              ...change,
              revision: changeRevision(change),
              before: current.body,
              after: current.body,
            }
          : change;
      }
    } else {
      const before = change.before;
      const clean =
        change.kind === "edit"
          ? before.length > 0 &&
            current.body.includes(before) &&
            current.body.indexOf(before) === current.body.lastIndexOf(before)
          : change.kind === "rule"
            ? current.body === before
            : change.kind === "rename"
              ? current.name === before
              : false;
      if (clean) return change;
    }
    return {
      ...change,
      stale: true,
      staleRevision: String(saved?.version ?? initialPublishedVersion),
    };
  }
  const allProposals = [...proposals, ...review.queue].map((proposal) => ({
    ...proposal,
    changes: proposal.changes.map(revalidate),
  }));
  function withdrawn(proposal: ReviewProposal, change: ReviewChange) {
    const retiredAsker =
      proposal.harness &&
      proposal.condition !== "decided" &&
      memberSession.state?.retiredKnowledgeAskers[
        knowledgeAskerKey(proposal.agent, proposal.sponsor)
      ];
    return (
      (withdrawnChanges.has(change.id) ||
        (proposal.id === "R-34" &&
          Boolean(crewRequests?.reviewWithdrawals?.[change.id])) ||
        Boolean(retiredAsker)) &&
      !decisionFor(change, decision)
    );
  }
  const queue = allProposals
    .map((proposal) => ({
      ...proposal,
      changes: proposal.changes.filter(
        (change) => !withdrawn(proposal, change),
      ),
    }))
    .filter(({ changes }) => changes.length > 0);
  const unapplied = allProposals.map((proposal) => ({
    ...proposal,
    changes: proposal.changes
      .filter(({ id }) => !appliedChanges.has(id))
      .map((change) =>
        withdrawn(proposal, change) ? { ...change, stale: true } : change,
      ),
  }));
  function published(before: Folder, decisions: Decisions) {
    let tree = projectLibrary(
      before,
      unapplied,
      decisions,
      (body, change, result) => {
        const saved = proposalDrafts.get(change.id);
        if (!saved || saved.relay) return undefined;
        if (result.after !== undefined && result.after !== change.after)
          return result.after;
        return saved.original?.body === saved.draft.body
          ? body
          : saved.draft.body;
      },
    );
    let wroteDraft = false;
    for (const proposal of unapplied.toReversed()) {
      for (const change of proposal.changes) {
        const saved = proposalDrafts.get(change.id);
        const result = decisionFor(change, decisions);
        if (!saved || change.stale || result?.kind !== "approved") continue;
        const entry = entriesIn(tree).find(({ id }) => id === change.entryId);
        if (!entry) continue;
        if (saved.relay && !saved.restoring) continue;
        const value = saved.draft;
        const original = saved.original;
        const changed = (field: keyof Draft) =>
          !saved.relay && (!original || original[field] !== value[field]);
        const next = {
          ...entry,
          ...(changed("name") && { name: value.name }),
          ...(changed("summary") && { summary: value.summary }),
          ...(changed("rule") && { rule: value.rule }),
          ...(changed("reviewBy") && {
            reviewBy: value.reviewBy,
            flag: entry.flag === "review-due" ? undefined : entry.flag,
          }),
          markedUpToDateBy: undefined,
          ...(changed("attachments") && { attachments: value.attachments }),
          removed: saved.restoring ? undefined : entry.removed,
        };
        const address = entryAddress(tree, entry.id);
        const folder =
          folderLabel(
            knowledgeFolderOptions(tree, format.compare),
            address?.path ?? [],
          ) ?? tree.name;
        tree = replaceInTree(
          tree,
          next,
          changed("folder") ? value.folder : folder,
        );
        wroteDraft = true;
      }
    }
    return wroteDraft ? projectLibrary(tree, [], decisions) : tree;
  }
  const [adoptedLibrary, setAdoptedLibrary] = useState<{
    root: Folder;
    decision: Decisions;
  }>();
  if (incomingRoot) {
    setAdoptedLibrary({ root: incomingRoot, decision });
    setRoot(incomingRoot);
    setPublishedLinkedRoot(incomingRoot);
    if (entriesIn(incomingRoot).find(({ id }) => id === active.id)?.removed) {
      setMode("read");
      setDialog(undefined);
    }
    setAppliedChanges(
      (prior) =>
        new Set([
          ...prior,
          ...Object.entries(decision).flatMap(([id, result]) =>
            result?.kind === "approved" ? [id] : [],
          ),
        ]),
    );
  }
  const publishedRoot = incomingRoot ?? published(root, decision);
  const previousLibrary = useRef({ root, decision });
  function publishLibrary() {
    if (routeSpace) libraryPublishers.set(publishedRoot, formId);
    if (linkedLibrary) linkedLibrary.onChange(publishedRoot);
    else
      pinSession.setKnowledge((previous) => ({
        ...previous,
        [knowledgeKey]: publishedRoot,
      }));
  }
  const shareLibrary = useEffectEvent(publishLibrary);
  useEffect(() => {
    if (adoptedLibrary?.root === root && adoptedLibrary.decision === decision) {
      previousLibrary.current = adoptedLibrary;
      return;
    }
    if (
      previousLibrary.current.root === root &&
      previousLibrary.current.decision === decision
    )
      return;
    previousLibrary.current = { root, decision };
    if (!unavailable) shareLibrary();
  }, [root, decision, adoptedLibrary, unavailable]);
  const ruleUse = Math.max(
    0,
    (scopedMetadata ? 0 : fixture.rules) +
      (ruleLength(publishedRoot) - initialRuleLength) / 100,
  );
  const publishedFolders = knowledgeFolderOptions(
    publishedRoot,
    format.compare,
  );
  const publishedFolderOf = (id: string) =>
    folderLabel(
      publishedFolders,
      entryAddress(publishedRoot, id)?.path ?? [],
    ) ?? publishedRoot.name;
  const available = entriesIn(publishedRoot);
  const linkedOwner =
    routeSpace && available.find(({ id }) => id === active.id);
  const openedFile =
    openedAttachment && fileSession.records[openedAttachment.href];
  const readableAttachment =
    openedAttachment &&
    (!routeSpace ||
      (linkedOwner &&
        !linkedOwner.removed &&
        !linkedOwner.proposed &&
        linkedOwner.attachments?.some(
          ({ href }) => href === openedAttachment.href,
        ) &&
        (!openedFile ||
          (!openedFile.removed &&
            openedFile.versions.some(({ deleted }) => !deleted)))))
      ? openedAttachment
      : undefined;
  if (openedAttachment && !readableAttachment) {
    setOpenedAttachment(undefined);
    if (linkedOwner?.removed) setMode("read");
  }
  const currentEntry = available.find(({ id }) => id === active.id) ?? active;
  function approvedVersion(entry: Entry, history: RecordedVersion[]) {
    const targetChanges = unapplied.flatMap(({ changes }) =>
      changes.filter((change) => change.entryId === entry.id && !change.stale),
    );
    const groups = new Map<
      string,
      [string, NonNullable<Decisions[string]>][]
    >();
    const accumulated: Record<string, Decisions[string]> = {};
    for (const [id, choice] of Object.entries(decision)) {
      const change = targetChanges.find((item) => item.id === id);
      if (
        !change ||
        choice?.kind !== "approved" ||
        !decisionFor(change, decision)
      ) {
        accumulated[id] = choice;
        continue;
      }
      const key = choice.recordedBy?.at ?? id;
      groups.set(key, [...(groups.get(key) ?? []), [id, choice]]);
    }
    let versions = history;
    for (const choices of groups.values()) {
      Object.assign(accumulated, Object.fromEntries(choices));
      const tree = published(root, accumulated);
      const approved = entriesIn(tree).find(({ id }) => id === entry.id);
      if (!approved?.approver) continue;
      const path = entryAddress(tree, entry.id)?.path ?? [];
      const folder =
        folderLabel(knowledgeFolderOptions(tree, format.compare), path) ??
        tree.name;
      versions = [
        {
          n: (versions[0]?.n ?? 0) + 1,
          draft: seedDraft(approved, folder),
          facts: versionFacts(approved),
          kind: approved.removed ? "removed" : "approved",
          writer: writerOf(approved),
          channel: { code: "web", values: {}, words: "on the web" },
          person: approved.approver.name,
          date: approved.approver.date,
        },
        ...versions,
      ];
    }
    return versions;
  }
  const versions = approvedVersion(currentEntry, savedVersions);
  const current =
    versions.find(({ draft }) => Boolean(draft))?.draft ?? savedDraft;
  const [rebased, setRebased] = useState<Draft>();
  const opened = {
    ...current,
    path: [
      ...(entryAddress(root, active.id)?.path ?? []),
      active.slug ?? active.id,
    ].join("/"),
  };
  const base = rebased ?? (creating ? newEntryDraft : opened);
  const conflict =
    conflictStates.includes(state) && !rebased
      ? {
          latest: newerVersion(state, base),
          who: "Dana Brooks",
          date: today,
        }
      : undefined;
  const chosen = versions.find(({ n }) => n === selected);
  const submitted = queue.find(
    (proposal) =>
      proposals.some(({ id }) => id === proposal.id) &&
      proposal.changes.some(({ entryId }) => entryId === active.id),
  );
  const entryProposal =
    active.waitingChanges &&
    queue.find((proposal) =>
      proposal.changes.some(({ entryId }) => entryId === active.id),
    );
  const addressedProposal =
    submitted ??
    queue.find(({ id }) => id === proposedRule?.id) ??
    (entryProposal || undefined);
  const proposalErased =
    addressedProposal && erasedProposals.has(addressedProposal.id);
  const changesHere =
    addressedProposal?.changes.filter(({ entryId }) => entryId === active.id) ??
    [];
  const pendingCount = proposalErased
    ? 0
    : changesHere.filter(
        (change) => !change.stale && !decisionFor(change, decision),
      ).length;
  const waiting: Waiting | undefined =
    addressedProposal &&
    addressedProposal.group !== "agents" &&
    pendingCount > 0 &&
    !viewer &&
    state !== "rule-sent"
      ? {
          actor: addressedProposal.agent,
          harness: addressedProposal.harness,
          group: addressedProposal.group,
          count: pendingCount,
          ...(pendingCount === 1 ? { entry: currentEntry.name } : {}),
          age: addressedProposal.age,
        }
      : undefined;
  const projected = withEntryFacts(
    publishedRoot,
    addressedProposal || active.rule
      ? {
          ...currentEntry,
          waitingChanges: pendingCount,
          changeWaiting: pendingCount > 0,
        }
      : currentEntry,
  );
  const entryHref = (id: string) => {
    const address = entryAddress(publishedRoot, id);
    return knowledgeHref(
      home,
      levelsAt(publishedRoot, address?.path ?? []),
      available.find((item) => item.id === id),
    );
  };
  const pinReader = storyPinReader(access.id, frameViewer?.name ?? who);
  const entryPinRecord = knowledgePin(
    currentEntry,
    entryHref(currentEntry.id),
    spaceId,
  );
  const pin = useStoryRecordPin(
    entryPinRecord,
    pinReader,
    {
      readable: !unavailable && edge !== "busy" && !currentEntry.removed,
      writable: writable && !archived,
      lead: spaceLead(access),
    },
    state === "viewer" ? colleaguePin(entryPinRecord) : undefined,
  );
  useLayoutEffect(() => {
    for (const entry of routeSpace ? [] : entriesIn(root)) {
      pins.checkRecord(
        { space: spaceId, id: entry.id, kind: "entry", title: entry.name },
        () => {
          const current = available.find(({ id }) => id === entry.id);
          return !current || current.removed
            ? "You can no longer open this entry."
            : undefined;
        },
      );
    }
    const attachments: { id: string; name: string; open: boolean }[] = [];
    for (const [id, { draft }] of proposalDrafts) {
      const attached = draft.attachments?.at(-1);
      if (!attached) continue;
      const open = queue.some(
        (proposal) =>
          proposal.condition !== "decided" &&
          !erasedProposals.has(proposal.id) &&
          proposal.changes.some(
            (change) =>
              change.id === id &&
              !change.stale &&
              !decisionFor(change, decision),
          ),
      );
      attachments.push({
        id: attachmentPinId(attached.href),
        name: attached.name,
        open,
      });
    }
    for (const [id, refusal] of proposalPinRefusals(attachments)) {
      pins.guardPin(
        { space: spaceId, id, kind: "file", title: id },
        () => refusal,
      );
    }
  });
  const folderNames = folderOptions.map(({ label }) => label);
  const actionActor = frameViewer?.name ?? who;
  const initials = frameViewer?.initial ?? frame.viewer.initial;

  function open(location: Location) {
    setLocation(location);
    setQuery("");
    const next = entriesIn(root).find(({ id }) => id === location.entryId);
    if (next && next.id !== active.id) {
      const saved = revisions[next.id];
      const history =
        saved ??
        versionsFor(
          next,
          folderOf(next.id),
          "default",

          scopedMetadata,
        );
      setActive(next);
      if (!saved) setVersions(history, next.id);
      const entry = available.find(({ id }) => id === next.id) ?? next;
      setSelected(approvedVersion(entry, history)[0]?.n ?? 1);
    } else if (!next && location.entryId) {
      const entry = available.find(({ id }) => id === location.entryId);
      if (entry) {
        setActive(entry);
        setSelected(
          approvedVersion(entry, revisions[entry.id] ?? [])[0]?.n ?? 1,
        );
      }
    }
  }

  function pathTaken(value: Pick<Draft, "folder" | "name">, except?: string) {
    return available.some(
      (entry) =>
        !entry.removed &&
        entry.id !== except &&
        sameEntryPath(
          { folder: publishedFolderOf(entry.id), name: entry.name },
          value,
        ),
    );
  }

  function restoreNameTaken(name: string) {
    return pathTaken(
      { name, folder: chosen?.draft?.folder ?? current.folder },
      active.id,
    );
  }

  function edit(create: boolean) {
    if (!writable) return;
    setEditingReversal(undefined);
    setCreating(create);
    setDraft(
      create
        ? {
            ...newEntryDraft,
            folder: location.path.length
              ? selectedFolder(location.path)
              : (folderOptions[0]?.label ?? newEntryDraft.folder),
          }
        : current,
    );
    setMode("edit");
  }

  function openReversal(
    entryId: string,
    {
      proposalId,
      changeId,
    }: Pick<ReviewEntryIntent, "proposalId" | "changeId">,
  ) {
    const change = queue
      .find(
        ({ id, condition }) => id === proposalId && condition === "reversing",
      )
      ?.changes.find(
        ({ id, entryId: target }) => id === changeId && target === entryId,
      );
    return change && !decisionFor(change, decision) ? change : undefined;
  }

  function editReversalEntry(entryId: string, intent: ReviewEntryIntent) {
    if (!writable || !spaceLead(access) || !openReversal(entryId, intent))
      return;
    const entry = available.find(({ id }) => id === entryId);
    const address = entryAddress(publishedRoot, entryId);
    if (!address || !entry || entry.removed) return;
    open(address);
    setDraft(seedDraft(entry, selectedFolder(address.path)));
    setCreating(false);
    setEditingReversal(intent);
    setMode("edit");
  }

  function nextEntryId(name: string) {
    const baseId = slugifyKnowledgeSegment(name) || "entry";
    const used = new Set([
      ...entriesIn(publishedRoot).flatMap(({ id, slug }) =>
        slug ? [id, slug] : [id],
      ),
      ...queue.flatMap(({ changes }) => changes.map(({ entryId }) => entryId)),
      ...Object.keys(revisions),
    ]);
    let id = baseId;
    for (
      let suffix = 2;
      used.has(id) ||
      sampleKnowledgeAliasExists(spaceId, id, pinSession.knowledgeAliasOwner);
      suffix += 1
    ) {
      id = `${baseId}-${String(suffix)}`;
    }
    return id;
  }

  function newAttachments(value: Draft, href: string) {
    const target = href + "-" + crypto.randomUUID();
    return entryAttachments(value, target, actionActor);
  }

  function draftEntry(
    id: string,
    value: Draft,
    attachments: Entry["attachments"],
    previous?: Entry,
  ): Entry {
    return {
      ...(previous ?? { dailyReads: [] }),
      id,
      name: value.name,
      summary: value.summary,
      body: value.body,
      rule: value.rule,
      reviewBy: value.reviewBy,
      flag: previous?.flag === "review-due" ? undefined : previous?.flag,
      attachments,
      changedAt: new Date().toISOString(),
      markedUpToDateBy: undefined,
      writtenBy: { name: actionActor, initials, date: today },
    };
  }

  function storeAttachment(value: Draft, attachments: Entry["attachments"]) {
    // The newly picked file is the last one.
    const attachment = attachments?.at(-1);
    if (attachment && value.attachmentFile) {
      const file = value.attachmentFile;
      if (routedFiles)
        routedFiles.storeAttachment(attachmentRecord(attachment, file), file);
      else
        setAttachmentFiles((files) => ({ ...files, [attachment.href]: file }));
    }
  }

  function retainApprovedChanges(id: string) {
    const alreadyPublished = unapplied.flatMap(({ changes }) =>
      changes.flatMap((change) =>
        change.entryId === id &&
        !change.stale &&
        decisionFor(change, decision)?.kind === "approved"
          ? [change.id]
          : [],
      ),
    );
    if (alreadyPublished.length)
      setAppliedChanges((prior) => new Set([...prior, ...alreadyPublished]));
  }

  function saveAuthorRevision(id: string) {
    setAuthorRevisions((prior) => ({ ...prior, [id]: (prior[id] ?? 0) + 1 }));
    retainApprovedChanges(id);
  }

  function updateEntry(
    value: Draft,
    kind: "written" | "removed" | "restored",
    replay?: {
      from: number;
      source: RecordedVersion;
      takenBack?: { version: number; person: string };
    },
  ) {
    const id = creating ? nextEntryId(value.name) : active.id;
    const n = creating ? 1 : (versions[0]?.n ?? 0) + 1;
    const attachments = newAttachments(
      value,
      `${spaceHref}/files/${id}-attachment-${String(n)}`,
    );
    const next: Entry = {
      ...draftEntry(
        id,
        value,
        attachments,
        creating ? undefined : currentEntry,
      ),
      ...(replay && {
        slug:
          value.name === replay.source.draft?.name
            ? replay.source.facts?.slug
            : slugifyKnowledgeSegment(value.name) || undefined,
        fresh: replay.source.facts?.fresh,
        flag: replay.source.facts?.flag,
      }),
      ...(replay?.takenBack && {
        putBack: {
          change: "taken_back" as const,
          version: replay.takenBack.version,
          fromVersion: replay.source.n,
          name: replay.takenBack.person,
          date: today,
        },
      }),
      removed:
        kind === "removed"
          ? { name: actionActor, date: today }
          : replay?.takenBack
            ? replay.source.facts?.removed
            : undefined,
      approver:
        creating || kind === "written"
          ? undefined
          : replay
            ? replay.source.facts?.approver
            : currentEntry.approver,
    };
    storeAttachment(value, attachments);
    const nextVersion: RecordedVersion = {
      n,
      draft: {
        ...value,
        attachments,
        attachmentFile: undefined,
      },
      facts: versionFacts(next),
      person: actionActor,
      date: today,
      kind,
      from: replay?.from,
      takenBack: replay?.takenBack,
      mayTakeBack: false,
    };
    const tree = replaceInTree(root, next, value.folder, creating);
    setRoot(tree);
    setLocation(entryAddress(tree, next.id) ?? { path: [] });
    setActive(next);
    if (!creating) saveAuthorRevision(id);
    setVersions(creating ? [nextVersion] : [nextVersion, ...versions], next.id);
    setSelected(n);
    setCreating(false);
  }

  function propose(value: Draft, restoring = false) {
    const id = nextProposalId();
    const entryId = creating ? nextEntryId(value.name) : active.id;
    const destination = entryFolderPath(root, value.folder);
    const proposal: ReviewProposal = {
      id,
      title: restoring ? `Restore ${active.name}` : `Update ${value.name}`,
      folder: destination.join("/") || root.id,
      age: "now",
      hours: 0,
      agent: actionActor,
      sponsor: actionActor,
      group: "you",
      rationale: "Updated guidance for this entry.",
      changes: [
        {
          id: id + "-change",
          title: value.name,
          entryId,
          kind: creating ? "new" : current.rule || value.rule ? "rule" : "edit",
          name: value.name,
          summary: value.summary,
          before: creating ? "" : current.body,
          after: value.body,
          placement: value.folder,
          effects: [],
          ...(value.attachmentFile
            ? {
                attached: [
                  {
                    id: `${entryId}-attachment`,
                    key: "F-30",
                    short_link: null,
                    name: value.attachmentFile.name,
                  },
                ],
              }
            : {}),
        },
      ],
    };
    submitProposal(proposal);
    const changeId = id + "-change";
    const attachmentId = creating
      ? `${entryId}-attachment-1`
      : `${entryId}-attachment-${changeId}`;
    const proposedAttachments = newAttachments(
      value,
      `${spaceHref}/files/${attachmentId}`,
    );
    const pending = {
      ...(creating
        ? { ...draftEntry(entryId, value, proposedAttachments), proposed: true }
        : active),
      changeWaiting: true,
      waitingChanges: 1,
    };
    if (creating) {
      setVersions([], entryId);
      setSelected(1);
    }
    const tree = replaceInTree(
      root,
      pending,
      creating ? value.folder : folderOf(active.id),
      creating,
    );
    setActive(pending);
    storeAttachment(value, proposedAttachments);
    setProposalDrafts((prior) =>
      new Map(prior).set(changeId, {
        draft: {
          ...value,
          attachments: proposedAttachments,
          attachmentFile: undefined,
        },
        base: authorRevisions[entryId] ?? 0,
        version: versions.find(({ draft }) => Boolean(draft))?.n ?? 1,
        original: creating ? undefined : current,
        restoring,
      }),
    );
    setRoot(tree);
    setLocation(entryAddress(tree, entryId) ?? { path: [] });
    setCreating(false);
    setReceipt(
      creating
        ? "Sent for approval. Readers don’t see the entry until it’s approved."
        : "Sent for approval. Readers still see the current version.",
    );
  }

  function commit(path?: string) {
    if (!dialog) return;
    const erasure = dialog.startsWith("erase");
    if (erasure ? !canErase : dialog !== "discard" && !writable) return;
    if (dialog === "discard") {
      setEditingReversal(undefined);
      setMode("read");
    }
    if (dialog === "publish") {
      if (pathTaken(draft, creating ? undefined : active.id)) {
        setReceipt(
          "This folder already has an entry with this title. Choose another title.",
        );
        setDialog(undefined);
        return;
      }
      if (contributor) propose(draft);
      else {
        updateEntry(draft, "written");
        if (
          editingReversal &&
          spaceLead(access) &&
          openReversal(active.id, editingReversal)
        ) {
          setWithdrawnChanges(
            (prior) => new Set([...prior, editingReversal.changeId]),
          );
        }
        setEditingReversal(undefined);
        setReceipt("Published");
      }
      setMode("read");
    }
    if (dialog === "remove") {
      updateEntry(current, "removed");
      setMode("history");
      setReceipt("Entry removed");
    }
    if (dialog === "restore") {
      const source =
        chosen?.kind === "removed"
          ? versions.find(({ n, draft }) => n < chosen.n && Boolean(draft))
          : chosen;
      if (source?.draft) {
        const value = { ...source.draft, name: path || source.draft.name };
        if (
          pathTaken(value, active.id) ||
          (state === "restore-taken" && !path)
        ) {
          setReceipt("This title is taken. Choose a new title.");
          return;
        }
        if (contributor) propose(value, true);
        else {
          updateEntry(value, "restored", { from: source.n, source });
          setReceipt(`Restored from v${String(source.n)}`);
          setMode("read");
        }
      }
    }
    if (dialog === "erase" || dialog === "erase-version") {
      const remaining = versions.filter(
        ({ n, draft }) => n !== selected && Boolean(draft),
      );
      const erasingEntry = dialog === "erase" || !remaining.length;
      const affected = queue.flatMap((proposal) =>
        proposal.changes.flatMap((change) => {
          const saved = proposalDrafts.get(change.id);
          const basis = saved
            ? saved.version
            : change.kind === "new" ||
                (change.kind === "rule" && !change.before)
              ? undefined
              : Number(change.staleRevision ?? initialPublishedVersion);
          return proposal.condition !== "decided" &&
            change.entryId === active.id &&
            !decisionFor(change, decision) &&
            (erasingEntry || basis === selected)
            ? [{ request: proposal.id, change: change.id }]
            : [];
        }),
      );
      if (affected.length)
        setWithdrawnChanges(
          (prior) =>
            new Set([...prior, ...affected.map(({ change }) => change)]),
        );
      const crewChanges = affected
        .filter(({ request }) => request === "R-34")
        .map(({ change }) => change);
      if (crewChanges.length)
        memberSession.update(
          (prior = initialMemberState("menu-members", access)) => ({
            ...prior,
            crewRequests: withdrawCrewReview(
              prior.crewRequests,
              "A version of Crew plan limits was erased",
              crewChanges,
            ),
          }),
        );
      const keptFiles = new Set(
        erasingEntry
          ? []
          : remaining.flatMap(({ draft }) =>
              (draft?.attachments ?? []).map(({ href }) => href),
            ),
      );
      const erasedAttachments = versions.flatMap(({ n, draft }) =>
        erasingEntry || n === selected
          ? (draft?.attachments ?? []).flatMap(({ href }) =>
              keptFiles.has(href) ? [] : [href],
            )
          : [],
      );
      if (erasingEntry)
        erasedAttachments.push(
          ...(currentEntry.attachments ?? []).map(({ href }) => href),
        );
      for (const href of erasedAttachments) {
        const erased = {
          space: spaceId,
          kind: "file",
          id: attachmentPinId(href),
          title: href,
        } as const;
        if (!routeSpace)
          pins.checkRecord(erased, () => "You can no longer open this copy.");
        pins.forget(erased);
      }
      if (erasingEntry) {
        if (!routeSpace)
          pins.checkRecord(
            entryPinRecord,
            () => "You can no longer open this entry.",
          );
        pins.forget(entryPinRecord);
      }
      setAttachmentFiles((files) =>
        Object.fromEntries(
          Object.entries(files).filter(
            ([href]) => !erasedAttachments.includes(href),
          ),
        ),
      );
      fileSession.removeFiles(erasedAttachments);
      const inForce = versions.find(({ draft }) => Boolean(draft));
      if (erasingEntry)
        setProposals((previous) =>
          previous.filter(({ changes }) =>
            changes.every(({ entryId }) => entryId !== active.id),
          ),
        );
      if (erasingEntry || selected === inForce?.n)
        saveAuthorRevision(active.id);
      else retainApprovedChanges(active.id);
      if (dialog === "erase" || !remaining.length) {
        setRoot(stripEntry(root, active.id));
        setVersions([]);
        setArchived(true);
      } else {
        const newest = requiredFixture(
          remaining[0],
          "latest remaining version",
        );
        const kept = selected === inForce?.n ? newest.draft : undefined;
        const latest = kept
          ? {
              ...currentEntry,
              ...newest.facts,
              name: kept.name,
              body: kept.body,
              summary: kept.summary,
              rule: kept.rule,
              reviewBy: kept.reviewBy,
              attachments: kept.attachments,
            }
          : currentEntry;
        setActive(latest);
        const tree = replaceInTree(
          root,
          latest,
          kept?.folder ?? publishedFolderOf(active.id),
        );
        if (kept) {
          setLocation(entryAddress(tree, active.id) ?? { path: [] });
        }
        setRoot(tree);
        setVersions(
          versions.map((item) =>
            item.n === selected
              ? {
                  n: selected,
                  person: actionActor,
                  date: today,
                  kind: "erased",
                }
              : item,
          ),
        );
      }
      setReceipt(
        dialog === "erase"
          ? "Entry erased"
          : `v${String(selected)} erased by ${actionActor} · ${today}`,
      );
    }
    if (dialog === "erase-proposal") {
      if (!addressedProposal || !changesHere.length || pendingCount) return;
      setErasedProposals(
        (previous) => new Set([...previous, addressedProposal.id]),
      );
      setReceipt(`Change erased by ${actionActor} · ${today}`);
    }
    setDialog(undefined);
  }

  const copyScope =
    mode === "read" && !addressBlocked
      ? webBase + entryHref(currentEntry.id)
      : undefined;
  const clipboard = useSampleCopy(phone, copyScope);

  function onAction(action: string) {
    if (action === "/new-entry") {
      edit(true);
      return;
    }
    if (action === "/review") {
      openReview();
      return;
    }
    if (action === "/edit" || action === "/fix-links") {
      edit(false);
      return;
    }
    if (action === "/history") {
      setSelected(versions[0]?.n ?? 1);
      setMode("history");
      return;
    }
    if (action === "/remove" && writable) {
      setDialog("remove");
      return;
    }
    if (action === "/erase" && canErase) {
      setDialog("erase");
      return;
    }
    if (action === "/erase-rights" && admin) {
      setReceipt("Only a space Owner can erase Knowledge for good.");
      return;
    }
    const opened = currentEntry.attachments?.find(
      ({ href }) => href === action,
    );
    if (opened) {
      if (
        routeSpace &&
        action.startsWith(home + "/") &&
        !(routedFiles?.attachments[action] ?? attachmentFiles[action])
      )
        navigateStory(action);
      else setOpenedAttachment(opened);
      return;
    }
    if (action === "/copy-link") {
      if (copyScope === undefined) return;
      const location = entryAddress(publishedRoot, currentEntry.id);
      if (!location) return;
      const link = sampleKnowledgeCopy(
        webBase,
        spaceId,
        publishedRoot,
        location,
        pinSession.knowledgeAliasOwner,
      );
      if (!link) return;
      publishLibrary();
      void clipboard.copy(link).then((copied) => {
        if (copied) setReceipt("Link copied.");
      });
      return;
    }
    if (action === "/entry-reads") {
      setInfo({
        title: "Agent reads",
        text: `${String(active.dailyReads.reduce((sum, count) => sum + count, 0))} reads in ${String(active.readsInTasks ?? 0)} tasks, last 14 days`,
      });
      return;
    }
    const target = available.find(({ id }) => entryHref(id) === action);
    const addressed = target && entryAddress(publishedRoot, target.id);
    if (addressed) {
      open(addressed);
      setMode("read");
    } else if (routeSpace && action.startsWith("/")) navigateStory(action);
  }

  function openReview() {
    if (!writable || contributor) return;
    setProposalState(
      ruleStates.has(state) || active.rule ? "review-rule" : "focused",
    );
    setMode("review");
  }

  const selectedProposal = addressedProposal?.id ?? review.initial;

  const off = !writable;
  const menu = [
    ...(writable &&
    spaceLead(access) &&
    !pendingCount &&
    !proposalErased &&
    changesHere.some((change) => change.stale)
      ? [{ id: "/review", label: "Review" }]
      : []),
    ...(!viewer && !contributor
      ? [{ id: "/remove", label: "Remove entry", disabled: off }]
      : []),
    ...(hasEraseAuthority
      ? [{ id: "/erase", label: "Erase for good", disabled: !canErase }]
      : []),
  ];
  const canVoid = (version: EntryVersion) => Boolean(version.mayTakeBack);

  function handleHistoryDialog(next: EntryHistoryDialog) {
    if (next === "not-me") {
      if (!chosen || !canVoid(chosen)) return;
      const inForce = versions.find(({ draft }) => Boolean(draft));
      const later = inForce?.n !== chosen.n;
      const effects = later
        ? [
            `Keeps v${String(inForce?.n ?? chosen.n)} of ${active.name} and opens a Proposal reversing v${String(chosen.n)}’s change`,
          ]
        : [
            `Restores v${String(Math.max(1, chosen.n - 1))} of ${active.name} and reopens the change for you to review`,
          ];
      setTakeBackEffects({ version: chosen, effects });
      return;
    }
    setDialog(next);
  }

  function confirmTakeBack() {
    if (!takeBackEffects) return;
    const target = takeBackEffects.version;
    setTakeBackEffects(undefined);
    const before = versions.find(
      ({ n, draft }) => n < target.n && Boolean(draft),
    );
    const inForce = versions.find(({ draft }) => Boolean(draft));
    const later = inForce?.n !== target.n;
    const id =
      later && !proposals.some(({ id }) => id === "R-56")
        ? "R-56"
        : nextProposalId();
    const changeId = `${id}-change`;
    const draftForReview = target.draft ?? current;
    const proposer = target.facts?.writtenBy;
    const author = proposer?.name ?? target.person;
    const difference = later
      ? before?.draft
        ? bodyChange(draftForReview.body, before.draft.body)
        : { before: "", after: draftForReview.body }
      : bodyChange(before?.draft?.body ?? "", draftForReview.body);
    const folder = entryAddress(publishedRoot, active.id)?.path ?? [];
    submitProposal({
      id,
      title: later
        ? `v${String(target.n)}’s change was taken back by ${actionActor} (Not me); review it.`
        : `Review v${String(target.n)}’s change to ${active.name}`,
      folder: folder.join("/") || root.id,
      age: "now",
      hours: 0,
      agent: later ? "Lorebay" : author,
      harness: later ? "" : (proposer?.harness ?? ""),
      sponsor: later ? actionActor : (proposer?.forWhom?.name ?? author),
      rationale: "",
      group: "you",
      condition: later ? "reversing" : undefined,
      changes: [
        {
          id: changeId,
          title: active.name,
          entryId: active.id,
          kind: !later && !before ? "new" : "edit",
          ...difference,
          placement: current.folder,
          effects: later ? ["The current version remains in force."] : [],
        },
      ],
    });
    setProposalDrafts((prior) =>
      new Map(prior).set(changeId, {
        draft: draftForReview,
        base: (authorRevisions[active.id] ?? 0) + (later ? 0 : 1),
        version: later
          ? (inForce?.n ?? target.n)
          : (versions[0]?.n ?? target.n) + 1,
        restoring: !later && !before,
        relay: later ? "reversal" : "reopened",
      }),
    );
    if (later) {
      setMode("review");
      setReceipt({ entryId: active.id, proposalId: id, changeId });
    } else {
      if (before?.draft)
        updateEntry(before.draft, "restored", {
          from: target.n,
          source: before,
          takenBack: { version: target.n, person: actionActor },
        });
      else updateEntry(current, "removed");
      setReceipt(`v${String(target.n)} taken back by ${actionActor} (Not me)`);
    }
    setVersions((history) =>
      history.map((version) =>
        version.n === target.n
          ? {
              ...version,
              relayedBy: undefined,
              mayTakeBack: false,
              takenBack: { version: target.n, person: actionActor },
              relayApproval: undefined,
              channel: undefined,
            }
          : version,
      ),
    );
  }
  function navigateRecord(href: string) {
    if (
      pinJourney &&
      [space, space + "/files", space + "/overview"].includes(href)
    ) {
      pinSession.setLayouts((current) =>
        current["crew:overview"]
          ? current
          : {
              ...current,
              "crew:overview": [widget("pinned", "L"), ...arranged],
            },
      );
      navigateStory(href);
      return;
    }
    if (href === home && routeSpace) navigateStory(home);
    else if (href === home) setMode("read");
    else onAction(href);
  }

  if (pinJourney && pinDestination)
    return (
      <SpaceStoryDestination
        href={pinDestination}
        phone={phone}

        session={pinSession}
        onBack={() => {
          navigateStory(undefined);
        }}
        navigate={navigateStory}
      />
    );
  if (spaceMenu.route) return spaceMenu.route;
  if (readableAttachment) {
    const { href } = readableAttachment;
    const file = routedFiles?.attachments[href] ?? attachmentFiles[href];
    const records =
      href === fileHref
        ? fileFixtures("attached")
            .filter(({ id }) => id === "rowanfield-logo")
            .map((record) => ({ ...record, href }))
        : [attachmentRecord(readableAttachment, file)];
    return (
      <FileViewStory
        key={href}
        state="attached"
        phone={phone}

        recordHref={href}
        records={records}
        attachmentFile={file}
        fileSession={fileSession}
        goalSession={linkedFindings}
        memberSession={memberSession}
        routed={
          routeSpace
            ? {
                space: routeSpace,
                access,
                tasks: roomTaskRecords(pinSession, spaceId, {
                  name: frameViewer?.name ?? who,
                  role: access.role,
                  writable,
                }),
                navigate: navigateStory,
                inlineCollection: true,
              }
            : undefined
        }
        context={{
          entryAttachment: true,
          knowledgeAttachmentHref: routedFiles || pinJourney ? href : undefined,
          authority: {
            name: frameViewer?.name ?? who,
            role: access.role,
            writable: writable && !archived,
          },
          readOnly: edge === "readonly",
          offline: edge === "offline",
          onRetry: () => {
            setEdge(undefined);
          },
        }}
        origin={{
          label: "Back to entry",
          onBack: () => {
            setOpenedAttachment(undefined);
          },
        }}
      />
    );
  }
  const scopedNavigation = {
    namespace: world.org.slug,
    spaceId,
    spaceSlug: matchRoute(spaceHref)?.params.space ?? spaceId,
    navigation: sampleNavigation(frame, navigateRecord, writable),
  };
  const ruleLimit = { used: ruleUse * 100, max: 10_000 };
  const editorImpact = ruleImpact(
    t,
    format,
    ruleLimit.used,
    ruleLimit.max,
    base.rule ? base.body : "",
    draft.rule ? draft.body : "",
  );
  const entryLinks = knowledgeLinks(root, home, available).markdown;
  const editorActions = {
    phone,
    formId,
    spaceName,
    base,
    draft,
    contributor,
    restriction: editorImpact.restriction,
    conflict: Boolean(conflict),
    onClose: (dirty: boolean) => {
      if (dirty) setDialog("discard");
      else {
        setEditingReversal(undefined);
        setMode("read");
      }
    },
  };
  const reviewConfirmation =
    dialog === "erase-proposal" && !phone && mode === "review";
  const confirmation:
    ReactElement<ComponentProps<typeof EntryConfirmation>> | undefined =
    dialog && (!reviewConfirmation || reviewPane) ? (
      <EntryConfirmation
        {...scopedNavigation}
        recordId={active.id}
        revision={versions[0]?.n ?? 1}
        canErase={canErase}
        erasePreview={
          erasePreviewStory
            ? {
                scopeKey: active.id,
                generation: erasePreviewGeneration,
                loading: state === "erase-preview-loading",
                changed: erasePreviewGeneration > 0,
                items: [
                  erasePreviewGeneration > 0 ? "Versions: 2" : "Versions: 1",
                  "Proposals: 0",
                  "Comments and replies: 0",
                  "Pins: 0",
                  "The entry, History, search, map, Rules and outlines lose this Knowledge. What agents already hold in their own tools can't be recalled.",
                ],
              }
            : state === "erase-version" && chosen
              ? {
                  scopeKey: active.id,
                  generation: 0,
                  loading: false,
                  items: [
                    `Version: v${String(chosen.n)}`,
                    "Proposals: 0",
                    "Comments and replies: 2",
                    "Pins: 0",
                    "This version and any change that wrote it lose their text, rationale, revisions, comments, replies and pins. History keeps the erased line and any decision stays. Open proposals based on it are withdrawn. What agents already hold in their own tools can't be recalled.",
                  ],
                }
              : undefined
        }
        emailOffered
        key={dialog}
        dialog={dialog}
        spaceName={spaceName}
        creating={creating}
        entryLinks={entryLinks}
        container={reviewConfirmation ? (reviewPane ?? undefined) : undefined}
        name={active.name}
        base={base}
        draft={draft}
        version={chosen}
        phone={phone}
        disabled={
          dialog.startsWith("erase") ? !canErase : off && dialog !== "discard"
        }
        contributor={contributor}
        pathConflict={restoreNameTaken}
        pathTaken={
          dialog === "restore" &&
          (state === "restore-taken" ||
            restoreNameTaken(chosen?.draft?.name ?? active.name))
        }
        ruleLimit={ruleLimit}
        incoming={
          dialog === "remove"
            ? incomingEntryLinks(available, active.id).map(({ id, name }) => ({
                id,
                title: name,
                folder: folderOf(id),
              }))
            : undefined
        }
        onClose={() => {
          setDialog(undefined);
        }}
        onConfirm={(path, subject) => {
          if (
            subject.namespace !== scopedNavigation.namespace ||
            subject.spaceId !== spaceId ||
            subject.recordId !== active.id ||
            subject.operation !== dialog ||
            subject.revision !== (versions[0]?.n ?? 1) ||
            subject.version !== chosen?.n
          )
            return {
              kind: "refused",
              message:
                "This entry changed before the decision could be applied.",
            };
          if (
            state === "erase-preview-changed" &&
            erasePreviewGeneration === 0
          ) {
            setErasePreviewGeneration(1);
            return undefined;
          }
          commit(path);
          return undefined;
        }}
      />
    ) : undefined;
  const confirmationPresence = (
    <ConfirmDialogPresence
      selection={confirmation}
      presentation={({ props: { dialog } }) =>
        phone &&
        (dialog.startsWith("erase") ||
          dialog === "remove" ||
          dialog === "publish" ||
          dialog === "restore" ||
          dialog === "discard")
          ? "sheet"
          : "dialog"
      }
    >
      {(confirmation, presence) => cloneElement(confirmation, { presence })}
    </ConfirmDialogPresence>
  );
  if (backAtSpaces)
    return (
      <DirectoryStory
        state="default"

        phone={phone}
        access={access}
        memberSession={memberSession}
      />
    );

  const receiptMessage =
    typeof receipt === "string"
      ? receipt
      : receipt && openReversal(receipt.entryId, receipt)
        ? "Current version stays in force. A reversing proposal is open."
        : undefined;
  const view = () => (
    <>
      {spaceMenu.overlay}
      {receiptMessage && (
        <Notice role="status" tone="success">
          {receiptMessage}
        </Notice>
      )}
      {addressBlocked ? (
        <AddressStateView
          state="unknown"
          phone={phone}
          backLabel="Back to Spaces"
          onBack={() => {
            setBackAtSpaces(true);
          }}
        />
      ) : mode === "review" && (!handoff || (writable && spaceLead(access))) ? (
        proposalErased ? (
          <section aria-label="Proposal decision">
            <h2>Review complete</h2>
            <p>Proposal erased. The decision record stays.</p>
            {queue
              .find(({ id }) => id === selectedProposal)
              ?.changes.map(({ id }) => {
                const result = decision[id];
                return (
                  result && (
                    <p key={id}>
                      Decision: {result.kind}
                      {result.reason ? ` · ${result.reason}` : ""}
                    </p>
                  )
                );
              })}
            <Button
              variant="ghost"
              size={phone ? "touch" : "lg"}
              onClick={() => {
                setMode("read");
              }}
            >
              Back to entry
            </Button>
          </section>
        ) : (
          <>
            {crewRequests?.reviewWithdrawal && (
              <Notice>
                R-34 · Review withdrawn · {crewRequests.reviewWithdrawal}
              </Notice>
            )}
            {reviewTransfer && selectedProposal === "R-34" && (
              <Notice>
                Passed to {reviewTransfer.name} from {reviewTransfer.from} ·{" "}
                {reviewTransfer.reason}
              </Notice>
            )}
            {reviewTransfer &&
              selectedProposal === "R-34" &&
              crewRequests.reviewSettlement && (
                <Notice>
                  R-34 · Review closed by {crewRequests.reviewSettlement.actor}{" "}
                  ·{" "}
                  <time dateTime={crewRequests.reviewSettlement.at}>
                    {new Intl.DateTimeFormat("en-US", {
                      month: "short",
                      day: "numeric",
                      hour: "numeric",
                      minute: "2-digit",
                    }).format(new Date(crewRequests.reviewSettlement.at))}
                  </time>{" "}
                  · on the {crewRequests.reviewSettlement.channel}
                </Notice>
              )}
            <ReviewView
              {...scopedNavigation}
              key={selectedProposal}
              proposals={queue}
              decisions={decision}
              completedAction={
                state === "erase-proposal" && canErase ? (
                  <Button
                    variant="secondary"
                    size={phone ? "touch" : "lg"}
                    onClick={() => {
                      setDialog("erase-proposal");
                    }}
                  >
                    Erase for good…
                  </Button>
                ) : undefined
              }
              paneRef={
                state === "erase-proposal" && !phone ? setReviewPane : undefined
              }
              otherWaits={
                handoff ? [] : review.others.map(({ hours }) => hours)
              }
              phone={phone}
              initial={selectedProposal}
              opening={review.opening}
              hiddenRules={review.hiddenRules}
              context={(proposal) => ({
                navigation: scopedNavigation.navigation,
                space: { name: spaceName, href: spaceHref },
                folderName:
                  proposalDrafts.get(proposal.changes[0]?.id ?? "")?.draft
                    .folder ?? proposal.folder,
                reviewer: {
                  kind: "person",
                  name: actionActor,
                  initials,
                },
                entries: available,
                baseHref: home,
                folders: folderOptions,
                entryHref,
                ruleLimit: { used: ruleUse * 100, max: 10_000 },
                preview: (_proposal, results) =>
                  published(root, {
                    ...decision,
                    ...results,
                  }),
              })}
              onEntry={(id, intent) => {
                if (intent?.kind === "edit-reversal") {
                  editReversalEntry(id, intent);
                  return;
                }
                const address = entryAddress(publishedRoot, id);
                if (!address) return;
                open(address);
                setEditingReversal(undefined);
                setMode("read");
              }}
              onBack={() => {
                if (handoff) handoff.onBack();
                else setMode("read");
              }}
              onSettle={(proposal, result) => {
                if (!writable || !spaceLead(access)) return;
                const currentProposal = queue.find(
                  ({ id }) => id === proposal.id,
                );
                if (!currentProposal) return;
                if (currentProposal.condition === "reversing") {
                  const dismissal = currentProposal.changes.find(
                    (change) =>
                      !decisionFor(change, decision) &&
                      decisionFor(change, result)?.kind === "declined",
                  );
                  if (dismissal) {
                    setWithdrawnChanges(
                      (prior) => new Set([...prior, dismissal.id]),
                    );
                    setMode("read");
                    setReceipt("Reversing proposal dismissed.");
                    return;
                  }
                }
                const valid = Object.fromEntries(
                  currentProposal.changes.flatMap((change) => {
                    const choice = decisionFor(change, result);
                    if (
                      choice?.kind === "approved" &&
                      proposalDrafts.get(change.id)?.relay === "reversal"
                    ) {
                      const liveEntry = available.find(
                        ({ id }) => id === change.entryId,
                      );
                      if (
                        !liveEntry ||
                        liveEntry.removed ||
                        !reversalApplies(liveEntry.body, change)
                      )
                        return [];
                    }
                    const saved = proposalDrafts.get(change.id);
                    const read = proposal.changes.find(
                      ({ id }) => id === change.id,
                    );
                    if (
                      saved?.original &&
                      !saved.relay &&
                      choice?.kind === "approved" &&
                      choice.after !== undefined &&
                      choice.after !== read?.after &&
                      available.find(({ id }) => id === change.entryId)
                        ?.body !== read?.before
                    )
                      return [];
                    return choice &&
                      !change.stale &&
                      !decisionFor(change, decision)
                      ? [[change.id, choice] as const]
                      : [];
                  }),
                );
                if (!Object.keys(valid).length) return;
                if (proposal.id === "R-34")
                  recordCrewReview(memberSession, access, valid);
                else {
                  const recordedBy = {
                    reviewer: {
                      kind: "person" as const,
                      name: actionActor,
                      initials,
                    },
                    at: new Date().toISOString(),
                  };
                  setDecision((prior) => ({
                    ...prior,
                    ...Object.fromEntries(
                      Object.entries(valid).map(([id, choice]) => [
                        id,
                        { ...choice, recordedBy },
                      ]),
                    ),
                  }));
                }
              }}
            />
          </>
        )
      ) : (
        <>
          {handoff && (
            <Button
              variant="ghost"
              size={phone ? "touch" : "lg"}
              onClick={handoff.onBack}
            >
              Back
            </Button>
          )}
          <KnowledgeView
            {...scopedNavigation}
            spaceBanner={entryNotice}
            pin={pin}
            spacePageLayout
            versionCount={versions[0]?.n}
            provenanceOpen={state === "provenance"}
            creatingEntry={mode === "edit" && creating}
            entryEditor={
              mode === "edit" ? (
                <EntryEditorPage
                  {...scopedNavigation}
                  phone={phone}
                  formId={formId}
                  hue={
                    levelsAt(projected, draft.folderPath ?? location.path).at(
                      -1,
                    )?.hue
                  }
                  spaceName={spaceName}
                  base={base}
                  draft={draft}
                  waitingBand={
                    !creating &&
                    writable &&
                    !contributor &&
                    waiting &&
                    addressedProposal &&
                    !addressedProposal.mine ? (
                      <EditorWaitingBand
                        hue={
                          levelsAt(projected, location.path).at(-1)?.hue ??
                          "rules"
                        }
                        phone={phone}
                        actor={
                          addressedProposal.person
                            ? {
                                name: addressedProposal.person.name,
                                type: "person",
                              }
                            : {
                                name: addressedProposal.agent,
                                bareName: addressedProposal.bareAgentName,
                                harness: waiting.harness,
                              }
                        }
                        count={waiting.count}
                        label={t("web.library.client.review")}
                        onReview={openReview}
                      />
                    ) : undefined
                  }
                  entries={available.filter(({ removed }) => !removed)}
                  folders={folderNames}
                  creating={creating}
                  canSetReviewDate={!contributor}
                  impact={editorImpact}
                  today={knowledgeDate}
                  removedSecrets={state === "secret-removed" ? 1 : undefined}
                  conflict={conflict}
                  onResolveConflict={(keep) => {
                    if (!conflict) return;
                    const next = rebaseDraft(
                      draft,
                      base,
                      conflict.latest,
                      keep,
                    );
                    setRebased(next.base);
                    setDraft(next.draft);
                  }}
                  folderOf={publishedFolderOf}
                  entryHref={entryHref}
                  entryLinks={entryLinks}
                  actions={<EntryEditorActions {...editorActions} />}
                  contributor={editorActions.contributor}
                  overlay={phone ? confirmationPresence : undefined}
                  onBack={() => {
                    editorActions.onClose(hasDraftChanges(draft, base));
                  }}
                  onUpdate={setDraft}
                  onDialog={setDialog}
                />
              ) : undefined
            }
            entryHistory={
              mode === "history" ? (
                <EntryHistory
                  {...scopedNavigation}
                  hue={
                    levelsAt(projected, location.path).at(-1)?.hue ?? "rules"
                  }
                  entry={{
                    ...currentEntry,
                    approver: (chosen ?? versions[0])?.relayApproval,
                  }}
                  versions={versions}
                  currentVersion={
                    versions.find(
                      ({ kind }) =>
                        kind !== "erased" &&
                        (active.removed
                          ? kind === "removed"
                          : kind !== "removed"),
                    )?.n
                  }
                  selected={selected}
                  phone={phone}
                  canRestore={canEdit}
                  asProposal={contributor}
                  canErase={hasEraseAuthority}
                  eraseDisabled={!canErase}
                  canVoid={canVoid}
                  disabled={off}
                  entryLinks={entryLinks}
                  onSelect={setSelected}
                  onBack={() => {
                    setMode("read");
                  }}
                  onDialog={handleHistoryDialog}
                />
              ) : undefined
            }
            root={projected}
            onBackToSpaces={() => {
              setBackAtSpaces(true);
            }}
            location={location}
            query={query}
            search={{
              state: "ready",
              words: query.trim(),
              page: 1,
              hits: searchSample(
                levelsAt(projected, location.path).at(-1) ?? projected,
                levelsAt(projected, location.path),
                query,
              ),
            }}
            phone={phone}

            edge={edge}
            readOnlyNotice={
              spaceArchived ? (
                <Notice>This space is archived.</Notice>
              ) : undefined
            }
            canReview={!viewer && !contributor}
            canEdit={canEdit}
            canFix={writable}
            canSeeProposed={!viewer}
            onLocation={open}
            onQuery={setQuery}
            onAction={onAction}
            onReview={openReview}
            entryActions={menu}
            onRetry={() => {
              setEdge(undefined);
            }}
            ruleUse={ruleUse}
            rulesLimitSetBy="Lorebay"
            asOf={knowledgeDate}
            spaceName={spaceName}
            waiting={waiting}
            changeLink={
              state === "rule-sent" ||
              (!viewer && !contributor && addressedProposal?.group === "agents")
                ? {
                    label: "See your change",
                    href: "#change",
                    variant: "quiet" as const,
                    open: openReview,
                  }
                : viewer || contributor
                  ? undefined
                  : {
                      label: "Review",
                      href: "#change",
                      open: openReview,
                    }
            }
            onHealth={() => {
              setInfo({
                title: "Knowledge health",
                text: "Review dates and broken links",
              });
            }}
            onFix={(entry) => {
              if (entry.flag === "broken-links") edit(false);
              else {
                const next = {
                  ...currentEntry,
                  flag: undefined,
                  reviewBy: undefined,
                  markedUpToDateBy: {
                    name: actionActor,
                    initials,
                    date: today,
                  },
                };
                setActive(next);
                setRoot(
                  replaceInTree(root, next, publishedFolderOf(active.id)),
                );
                retainApprovedChanges(active.id);
                const inForce = versions.find(({ draft }) => Boolean(draft));
                setVersions(
                  versions.map((version) =>
                    version.n === inForce?.n && version.draft
                      ? {
                          ...version,
                          draft: { ...version.draft, reviewBy: undefined },
                          facts: versionFacts(next),
                        }
                      : version,
                  ),
                );
                setReceipt(`Marked up to date by ${actionActor} · ${today}`);
              }
            }}
          />
        </>
      )}
      {!(phone && mode === "edit") && confirmationPresence}
      {takeBackEffects && (
        <TakeBackDialog
          effects={takeBackEffects.effects}
          phone={phone}
          onConfirm={confirmTakeBack}
          onClose={() => {
            setTakeBackEffects(undefined);
            requestAnimationFrame(() => {
              document
                .querySelector<HTMLButtonElement>(
                  '[data-knowledge-view] button[data-confirm="not-me"]:not(:disabled)',
                )
                ?.focus({ preventScroll: true });
            });
          }}
        />
      )}
      {info && (
        <Dialog
          open
          presentation={phone ? "sheet" : "dialog"}
          onOpenChange={(open) => {
            if (!open) setInfo(undefined);
          }}
        >
          <DialogBackdrop />
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{info.title}</DialogTitle>
            </DialogHeader>
            <p>{info.text}</p>
            <Button
              variant="secondary"
              onClick={() => {
                setInfo(undefined);
              }}
            >
              Back
            </Button>
          </DialogContent>
        </Dialog>
      )}
    </>
  );

  const readerFrame =
    handoff?.frame ??
    adjustTaskWaiting(
      access.id === "dana"
        ? spaceReaderFrame(frame, {
            space: "crew",
            lead: false,
            waiting: 0,
          })
        : {
            spaces: frame.spaces.map((item) =>
              item.id === "crew" ? { ...item, lead: spaceLead(access) } : item,
            ),
            counts: frame.counts,
          },
      "crew",
      crewRequestDelta(access.id, crewRequests),
    );
  const page = (
    <SampleAppFrame
      origin={{ session: pinSession, phone, access: access }}
      {...frame}
      {...readerFrame}
      area="spaces"
      section={addressBlocked ? undefined : "knowledge"}
      spaceId={addressBlocked ? undefined : spaceId}
      viewer={routedFrame?.viewer ?? frameViewer ?? frame.viewer}
      breadcrumb={
        addressBlocked
          ? undefined
          : {
              ancestors: [{ label: spaceName, href: spaceHref }],
              current: mode === "review" ? "Knowledge review" : "Knowledge",
            }
      }

      spacePageLayout
      scrollPhoneWorkspace
      phonePage="full"
      singleKeyShortcuts={shortcut}
      onSingleKeyShortcutsChange={setShortcut}
      onNavigate={navigateRecord}
      {...spaceMenu.frame(readerFrame.spaces, navigateRecord)}
      onCreateSpace={() => {
        onAction(orgPath);
      }}
      onSignOut={() => {
        onAction("/sign-out");
      }}
    >
      {view}
    </SampleAppFrame>
  );
  return (
    <SpaceStoryLinks navigate={navigateRecord}>
      {page}
      {copyScope !== undefined && clipboard.fallback}
    </SpaceStoryLinks>
  );
}

export const KnowledgeEntryStory = withStoryPins(KnowledgeRecordStory);
