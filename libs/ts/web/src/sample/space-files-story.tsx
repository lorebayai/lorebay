import { sampleBases } from "./ways-in";
import { useTranslations } from "#translator";
import { fileAttribution } from "../views/spaces/files/file-attribution";
import { useSampleCopy } from "./frame-search";
import { world } from "@lorebay/ui/story-data";
import { sampleNavigation } from "./frame";
import {
  FileView,
  type FileActionSubject,
} from "../views/spaces/files/file-view/file-view";
import type { FileAction } from "../views/spaces/files/file-view/file-record";
import type { FileActionResult } from "../views/spaces/files/file-view/file-view-activity";
import { routePath } from "../routes";
import { FrameWebBase } from "../shell/app-frame";
import { allowedRouteHref, basedRouteHref } from "../shell/route-navigation";
import { resolveFileSelection, sampleFileComparison } from "./file-address";
import {
  intersectSampleRouteScope,
  sampleRouteAddress,
  SampleRouteScope,
} from "./sample-destination";
import type { LinkCardRecord } from "../views/spaces/files/link-card/link-card-view";
import { overviewCatalogPins } from "./space-overview-widget-data";
import { storyFilePinReadable } from "./story-pin-projection";
import {
  recordPinControls,
  storyPinReader,
  usePinAccess,
  withStoryPins,
} from "./story-pin-controls";
import { physicalFilePin, linkPin } from "./story-pin-records";
import {
  catalogFilePins,
  catalogPinSeed,
  fileCatalog,
  landedFiles,
  landedFile,
  restoreCatalogCopy,
  trimProtection,
  versionVerdict,
  gigabyte,
  type Catalog,
} from "./space-file-catalog";
import type {
  FileAddress,
  FileCopy,
  FileViewRecord,
} from "../views/spaces/files/file-view/file-record";
import {
  FilesPageView,
  type FileReview,
  type FilesPageViewProps,
  type FilesWidget,
} from "../views/spaces/files/files-page/files-page-view";
import { SampleAppFrame } from "./frame-search";
import { AgentMark } from "@lorebay/ui/agent-mark";

import { Field, FieldDescription, FieldLabel } from "@lorebay/ui/field";
import { Input } from "@lorebay/ui/input";
import type { FileListRowProps } from "@lorebay/ui/file-list-row";
import { type FileShelfItem } from "@lorebay/ui/file-shelf";
import type { FilterField, FilterSelections } from "@lorebay/ui/filter-bar";
import { type LatestResult } from "@lorebay/ui/latest-results";

import type { StorageBreakdown, StorageProjection } from "@lorebay/ui/storage";
import { formatStorage } from "@lorebay/ui/storage-bar";
import type { PageWidget } from "@lorebay/ui/widget-grid";
import {
  BadgeCheck,
  ChartColumnIncreasing,
  Check,
  CircleHelp,
  ClipboardCheck,
  Clock,
  FilePenLine,
  Files,
  HardDrive,
  History,
  Layers,
  Pin,
  Target,
} from "lucide-react";
import { useContext, useEffect, useState, type ReactNode } from "react";
import {
  addSpaceWidgetToHome,
  currentSpaceFrame,
  storySpaceAttachments,
  SpaceStoryDestination,
  spaceWidgetLayout,
  spaceTaskAt,
  projectSpaceTask,
  SpaceStoryLinks,
  type SpaceStoryContext,
  recordSpaceVerdict,
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import {
  reviewPermissions,
  taskReviewWasWithdrawn,
  taskRequestKey,
  taskReviewRequestId,
  type TaskAuthority,
} from "./space-tasks";
import { orgName } from "./spaces";
import { sharedFrame } from "./frame";
import { requiredFixture } from "./required-fixture";
import { tested as faqTested } from "./task-rows";
import { fileHref } from "./space-files";
import {
  acceptedLately,
  fileDrafts,
  fileGoals,
  fileKinds,
  largestFiles,
  recentFiles,
  sinceYouLooked,
} from "./space-file-widgets";
import { currentSpaceAccess, goalAfterMemberChange } from "./space-access";
import { listGoalFixtures } from "./space-goals";
import {
  addressState,
  crewAddress,
  sampleSpaceNotice,
  spaceStoryViewer,
  spaceActor,
  spacesAddress,
} from "./spaces-shared";
import {
  age,
  caption,
  fieldNames,
  fileAccessWords,
  filesCheckEvidence,
  filtersFor,
  goals,
  matches,
  resultThumbnail,
  deletedCopyPreview,
  reviewNames,
  searchMatch,
  taskOf,
  filesResultTask,
  verdict,
  widgetNames,
  type FilesLibraryCopy,
  type LibraryFile,
  type WidgetKey,
} from "./space-files-data";
import css from "../views/spaces/spaces/space-content.module.css";

const trendToday = Date.UTC(2026, 10, 25);
const trendDay = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
function storageTrend(usedGb: number): StorageProjection {
  const perWeekGb = 4;
  const week = (offset: number, gb: number) => {
    const date = new Date(trendToday + offset * 7 * 86_400_000);
    return { id: date.toISOString(), label: trendDay.format(date), gb };
  };
  const behind = [43, 40, 36, 33, 33, 31, 29, 23, 19, 13, 6, 0];
  return {
    recorded: behind.map((gb, index) => week(index - 11, usedGb - gb)),
    projected: [1, 2, 3, 4].map((ahead) =>
      week(ahead, usedGb + ahead * perWeekGb),
    ),
    perWeekGb,
  };
}
const arrivals = [
  0, 1, 0, 3, 1, 1, 3, 0, 3, 1, 4, 3, 5, 0, 2, 1, 4, 2, 4, 1, 3, 1, 5, 2, 5, 4,
  2, 5, 6, 8,
];
const order: readonly PageWidget[] = [
  { id: "latest", kind: "latest", size: "L" },
  { id: "review", kind: "review", size: "M" },
  { id: "access", kind: "access", size: "S" },
  { id: "pinned", kind: "pinned", size: "M" },
  { id: "storage", kind: "storage", size: "S" },
  { id: "evidence", kind: "evidence", size: "L" },
];
const trendOrder = order.map((item) =>
  item.kind === "storage" ? { ...item, size: "L" as const } : item,
);
const otherOrder = [0, 2, 1, 3, 4, 5].map((index) =>
  requiredFixture(order[index], "Files layout"),
);
const addedOrder: readonly PageWidget[] = [
  ...order,
  { id: "drafts", kind: "drafts", size: "M" },
  { id: "largest", kind: "largest", size: "M" },
];
const limitOrder: readonly PageWidget[] = [
  ...order,
  { id: "accepted-lately", kind: "accepted-lately", size: "M" },
  { id: "by-goal", kind: "by-goal", size: "M" },
  { id: "since-you-looked", kind: "since-you-looked", size: "S" },
  { id: "drafts", kind: "drafts", size: "M" },
  { id: "recent-files", kind: "recent-files", size: "M" },
  { id: "largest", kind: "largest", size: "M" },
];
const furtherOrder: readonly PageWidget[] = [
  ...order,
  { id: "accepted-lately", kind: "accepted-lately", size: "M" },
  { id: "by-goal", kind: "by-goal", size: "M" },
  { id: "since-you-looked", kind: "since-you-looked", size: "S" },
  { id: "drafts", kind: "drafts", size: "M" },
  { id: "recent-files", kind: "recent-files", size: "M" },
  { id: "kinds", kind: "kinds", size: "S" },
  { id: "largest", kind: "largest", size: "M" },
];
const icons = {
  latest: Files,
  review: ClipboardCheck,
  access: CircleHelp,
  pinned: Pin,
  storage: HardDrive,
  evidence: Check,
  "accepted-lately": BadgeCheck,
  "by-goal": Target,
  "since-you-looked": History,
  drafts: FilePenLine,
  "recent-files": Clock,
  kinds: Layers,
  largest: ChartColumnIncreasing,
};
const standardFields = [
  "kind",
  "review",
  "goal",
  "agent",
  "task",
  "updated",
  "role",
  "evidence",
  "pinned",
  "access",
] as const;
const initialRecords: Readonly<Record<string, string>> = {
  "storage-stop": "faq",
  "pin-old": "launch-deck",
  "pinned-link": "refund-cap",
  "evidence-access": "board-notes",
};
const initialReviews: Readonly<Record<string, string>> = {
  review: "T-19",
  "review-other": "T-76",
};
const reviewMap = {
  accepted: "accepted",
  changes: "returned",
  declined: "declined",
} as const;
const fileType = {
  document: "Document",
  email: "Email",
  sheet: "Spreadsheet",
  link: "Link",
  deck: "Presentation",
  image: "Image",
  video: "Video",
  pdf: "PDF",
  archive: "Archive",
};
function copyDays(date: string, fallback: number) {
  const time = Date.parse(`${date}, 2026 UTC`);
  return Number.isFinite(time)
    ? Math.max(0, Math.round((Date.UTC(2026, 10, 25) - time) / 86400000))
    : fallback;
}

function author(name: string, harness?: string) {
  if (harness) return <AgentMark name={name} harness={harness} nested />;
  const actor = spaceActor(name);
  return actor.kind === "agent" ? (
    <AgentMark {...actor.agent} nested />
  ) : (
    actor.person.name
  );
}

function catalogUsage({ versions, limits }: Catalog) {
  const delta = Object.values(versions).reduce(
    (total, { record, versions }) => {
      const initialCurrent = Math.max(
        ...versions
          .filter(({ restoredFrom }) => restoredFrom === undefined)
          .map(({ number }) => number),
      );
      for (const copy of versions) {
        if (copy.restoredFrom === undefined) {
          if (copy.number === initialCurrent) total.current -= copy.bytes;
          else total.older -= copy.bytes;
        }
        if (copy.deleted) continue;
        if (copy.number === record.version) total.current += copy.bytes;
        else total.older += copy.bytes;
      }
      return total;
    },
    { current: 0, older: 0 },
  );
  const currentBytes = limits.current + delta.current;
  const olderBytes = limits.older + delta.older;
  const here = currentBytes + olderBytes + limits.evidence;
  const total = here + limits.other;
  return { currentBytes, olderBytes, here, total };
}

type FileStorySelection = {
  record?: string;
  task?: string;
  version?: string;
  compare?: string;
  review?: string;
  query?: string;
  library?: string;
  preset?: string;
  order?: string;
  layout?: string;
  trail?: string;
  trailVersion?: string;
};

function SpaceFilesStory({
  state = "default",
  phone = false,

  selection: initialSelection,
  recordAddress,
  spaceContext,
  storageFooter,
}: {
  state?: string;
  phone?: boolean;

  selection?: FileStorySelection;
  recordAddress?: { href: string; onBack: () => void };
  spaceContext?: SpaceStoryContext;
  storageFooter?: ReactNode;
}) {
  const t = useTranslations();
  const clipboard = useSampleCopy(phone);
  const webBase = useContext(FrameWebBase);
  const routedFrame = useRoutedSpaceFrame();
  const routeScope = intersectSampleRouteScope(
    useContext(SampleRouteScope),
    routedFrame,
  );
  const shortLink = basedRouteHref(webBase, "space_link", {
    token: "5pg7cm3w",
  });
  const prompt = shortLink
    ? `Add a file to a task in crew-launch: ${new URL(shortLink, sampleBases.web).href}`
    : undefined;
  const inheritedReader = useSpaceStoryReader();
  const profile = inheritedReader?.viewer ?? spaceStoryViewer(state);
  const reader = profile.name;
  const linkSession = useSpaceStorySession();
  const spaceName = spaceContext?.name ?? "Crew launch";
  const spaceHref = spaceContext
    ? routePath("space", { namespace: "rowanfield", space: spaceContext.slug })
    : crewAddress;
  const scopedFileHref = (file: LibraryFile) =>
    fileHref(file.filename, file.task).replace(crewAddress, spaceHref);
  const [landed] = useState(landedFiles);
  const [seedCatalog] = useState(() => fileCatalog(state, reader, landed));
  const [openingCatalog] = useState(() => linkSession.catalog ?? seedCatalog);
  const catalog = linkSession.catalog ?? openingCatalog;
  const { versions, limits } = catalog;
  const pinSpace = "crew";
  const pinDestination = { kind: "space", space: pinSpace } as const;
  const savedPins = linkSession.pins.pins(
    pinDestination,
    catalogPinSeed(catalog, pinSpace),
  );
  const pins = catalogFilePins(catalog, savedPins);
  const setCatalog = linkSession.setCatalog;
  useEffect(() => {
    setCatalog((current) => current ?? openingCatalog);
  }, [openingCatalog, setCatalog]);
  function updateCatalog<Field extends keyof Catalog>(
    field: Field,
    update: (current: Catalog[Field]) => Catalog[Field],
  ) {
    return linkSession.setCatalog((current) => {
      const existing = current ?? openingCatalog;
      const next = update(existing[field]);
      return next === existing[field]
        ? current
        : { ...existing, [field]: next };
    });
  }
  function catalogueAddress(href: string) {
    const url = new URL(href, sampleBases.web);
    const file = Object.values(versions).find(
      ({ record }) =>
        fileHref(record.filename, record.task) === url.pathname ||
        scopedFileHref(record) === url.pathname,
    );
    const physical =
      file && resolveFileSelection(url.searchParams, file.versions);
    if (!file || !physical) return;
    return {
      record: file.record.id,
      version:
        physical.version === undefined ? undefined : String(physical.version),
      compare: physical.compare?.join(".."),
    };
  }
  const [selection, setSelection] = useState<FileStorySelection>(() => ({
    ...initialSelection,
    ...(recordAddress &&
      (catalogueAddress(recordAddress.href) ?? { record: "" })),
  }));
  const [localFilters, setLocalFilters] = useState<FilterSelections>();
  const [phoneFiltersOpen, setPhoneFiltersOpen] = useState(
    state === "phone-filters",
  );
  const [items, setItems] = spaceWidgetLayout(
    linkSession,
    "crew",
    "files",
    state === "storage-trend"
      ? trendOrder
      : state === "limit"
        ? limitOrder
        : state === "further" || state === "further-empty"
          ? furtherOrder
          : state === "added" || state === "added-saved"
            ? addedOrder
            : order,
  );
  const [galleryOpen, setGalleryOpen] = useState(
    state === "gallery" || state === "limit",
  );
  const [trimOpen, setTrimOpen] = useState(state === "trim");
  const [trimNote, setTrimNote] = useState("");
  const [dialog, setDialog] =
    useState<NonNullable<FilesPageViewProps["file"]>["dialog"]>();
  const [receipt, setReceipt] = useState(
    state === "trimmed" ? "Trimmed 3 versions · freed 154 MB" : "",
  );
  const [conflict, setConflict] = useState(state === "conflict");
  const [recovered, setRecovered] = useState(false);
  const [failed, setFailed] = useState<WidgetKey | undefined>(
    state === "widget-failed"
      ? "evidence"
      : state === "results-failed"
        ? "latest"
        : undefined,
  );
  const [showGroups, setShowGroups] = useState<
    Readonly<Record<string, boolean>>
  >({});
  const [limit, setLimit] = useState(8);
  const [shortcuts, setShortcuts] = useState(true);
  const [destination, setDestination] = useSpaceStoryNavigation();
  const [limitWarning, setLimitWarning] = useState(false);

  useEffect(() => {
    const pop = () => {
      setDialog(undefined);
    };
    window.addEventListener("popstate", pop);
    return () => {
      window.removeEventListener("popstate", pop);
    };
  }, []);

  const readOnly =
    spaceContext?.archived ||
    state.startsWith("read-only") ||
    (state === "offline" && !recovered);
  const pinReader = storyPinReader(inheritedReader?.access.id, reader);
  const access = currentSpaceAccess(
    inheritedReader?.access ?? {
      id: pinReader.id,
      role: state.endsWith("viewer")
        ? "Viewer"
        : state === "contributor" || state === "empty"
          ? "Contributor"
          : state === "near-limit-admin"
            ? "Admin"
            : "Owner",
      availability: readOnly ? "read-only" : "ready",
    },
    linkSession.members,
  );
  const viewer = access.role === "Viewer";
  const canAct = !viewer && !readOnly && (inheritedReader?.writable ?? true);
  const authority: TaskAuthority = {
    name: reader,
    role: access.role,
    writable: canAct,
  };
  const isLead = authority.role === "Owner" || authority.role === "Admin";
  const canEdit = canAct && isLead;
  const pinAccess = {
    readable: !linkSession.members.state?.rows.some(
      ({ id, left }) => id === pinReader.id && left,
    ),
    writable: canAct,
    lead: isLead,
  };
  usePinAccess(linkSession.pins, pinSpace, pinReader, pinAccess);
  const canDelete =
    canAct &&
    authority.role !== "Contributor" &&
    !spaceContext?.archived &&
    (state !== "offline" || recovered);
  const raw = Object.values(versions);
  const { currentBytes, olderBytes, here, total } = catalogUsage(catalog);
  const limited = limits.cap !== undefined;
  const storage = (limited ? total : here) / gigabyte;
  const storageParts: StorageBreakdown["parts"] = [
    {
      id: "current",
      label: "Current files here",
      gb: currentBytes / gigabyte,
    },
    { id: "versions", label: "Older versions here", gb: olderBytes / gigabyte },
    {
      id: "evidence",
      label: "Evidence copies here",
      gb: limits.evidence / gigabyte,
    },
    ...(limited
      ? [
          {
            id: "other",
            label: "Other spaces",
            gb: limits.other / gigabyte,
          },
        ]
      : []),
  ];
  const resultHistory = linkSession.members.state?.results;
  function submittedVerdict(record: LibraryFile, copy?: FileCopy) {
    if (copy?.result === undefined || copy.deleted) return;
    return resultHistory?.[`${crewAddress}/tasks/${record.task}`]?.[copy.result]
      ?.decision;
  }
  function withdrawnReview(record: LibraryFile, copy?: FileCopy) {
    if (copy?.verdict !== "to review" || copy.result === undefined)
      return false;
    const task = filesResultTask(record.task, [record]);
    return (
      !!(
        task &&
        linkSession.members.state?.withdrawnTaskRequests[
          taskRequestKey(
            task,
            taskReviewRequestId({ ...task, version: copy.result }),
          )
        ]
      ) ||
      Boolean(
        spaceContext &&
        (spaceContext.archived ||
          !spaceContext.connectedAgents.includes(taskOf(record).agent)),
      )
    );
  }
  const allProjected = raw.map(({ record, versions }) => {
    const submitted = versions.find(
      ({ number }) => number === (record.submittedVersion ?? record.version),
    );
    const decision = submittedVerdict(record, submitted);
    const currentCopy = versions.find(
      ({ number }) => number === record.version,
    );
    return {
      ...record,
      pinned: pins[record.id]?.version,
      body: currentCopy?.source,
      days: currentCopy ? copyDays(currentCopy.date, record.days) : record.days,
      review: decision
        ? reviewMap[decision.verdict]
        : withdrawnReview(record, submitted)
          ? "delivered"
          : record.review,
    };
  });
  const projected = allProjected.filter(({ id }) =>
    versions[id]?.versions.some(({ deleted }) => !deleted),
  );
  const projectedById = new Map(allProjected.map((item) => [item.id, item]));
  const eligible = raw.flatMap((item) =>
    item.versions
      .filter(
        (copy) =>
          !copy.deleted &&
          copy.number !== item.record.version &&
          copy.bytes > 0 &&
          !Object.values(
            trimProtection(item, copy, pins[item.record.id]?.version),
          ).some(Boolean),
      )
      .map(({ number, bytes }) => ({ id: item.record.id, number, bytes })),
  );
  const trimSize = formatStorage(
    "en",
    eligible.reduce((sum, copy) => sum + copy.bytes, 0) / gigabyte,
  );
  const protectedCopies = raw.flatMap((item) =>
    item.versions
      .filter(({ deleted }) => !deleted)
      .map((copy) => trimProtection(item, copy, pins[item.record.id]?.version)),
  );
  const selectedId = selection.record ?? initialRecords[state] ?? "";
  const selectedVersion =
    selection.version !== undefined
      ? Number(selection.version)
      : state === "pin-old" && selectedId === "launch-deck"
        ? 3
        : undefined;
  const reviewKey =
    selection.review ??
    (selection.library === undefined ? initialReviews[state] : undefined);
  const query = selection.query ?? (state === "search" ? "launch" : "");
  const libraryMode =
    selection.library ??
    (state === "all-files-direct" || state === "all-files-person-added"
      ? "page"
      : ["all-files", "filtered", "no-match", "phone-filters"].includes(state)
        ? "panel"
        : "");
  const mode =
    libraryMode === "panel" || libraryMode === "page"
      ? libraryMode
      : query
        ? "search"
        : undefined;
  const preset = selection.preset ?? "all";
  const sorting = selection.order ?? (query ? "match" : "newest");
  const filters =
    localFilters ??
    (state === "filtered" || state === "phone-filters"
      ? { review: ["to-review"], goal: ["G-1"] }
      : state === "no-match"
        ? { kind: ["links"], review: ["to-review"] }
        : {});
  const revisionMode =
    selection.layout ??
    ([
      "editing",
      "conflict",
      "layout-race",
      "gallery",
      "added",
      "limit",
    ].includes(state)
      ? "edit"
      : "saved");

  function address(changes: FileStorySelection) {
    setSelection((current) => ({ ...current, ...changes }));
  }
  function openFile(id: string, version?: number) {
    setDialog(undefined);
    address({
      record: id,
      version: version === undefined ? undefined : String(version),
      compare: undefined,
      review: "",
    });
  }
  function openReview(task: string) {
    address({
      review: task,
      record: "",
      version: undefined,
      compare: undefined,
      trail: selectedId || undefined,
      trailVersion:
        selectedVersion === undefined ? undefined : String(selectedVersion),
    });
  }
  function close() {
    if (recordAddress && (unavailableRecord || !collectionHref)) {
      recordAddress.onBack();
      return;
    }
    const trail = selection.trail;
    if (reviewKey && trail) {
      openFile(
        trail,
        selection.trailVersion !== undefined
          ? Number(selection.trailVersion)
          : undefined,
      );
    } else if (selectedId || reviewKey)
      address({
        record: "",
        review: "",
        version: undefined,
        compare: undefined,
      });
    else address({ library: "" });
    setDialog(undefined);
  }
  function setSearch(search: string) {
    address({ query: search, order: undefined });
  }
  function updateFilters(next: FilterSelections) {
    setLocalFilters(next);
    setPhoneFiltersOpen(false);
    setLimit(8);
  }
  function navigate(href: string) {
    const url = new URL(href, "https://lorebay.example.com");
    const file = catalogueAddress(href);
    if (file) {
      setDialog(undefined);
      address({ ...file, review: "" });
      return;
    }
    if (!collectionHref) {
      setDestination(href);
      return;
    }
    const review = url.pathname.match(/\/tasks\/(T-\d+)/u)?.[1];
    if (review && url.searchParams.get("view") === "review") {
      const version = url.searchParams.get("v");
      if (
        version !== null &&
        Number(version) !== currentResultTask(review)?.version
      ) {
        setDestination(href);
        return;
      }
      openReview(review);
      return;
    }
    if (url.pathname.endsWith("/files")) {
      address({ library: "panel", record: "", review: "" });
      return;
    }
    setDestination(href);
  }
  function copyReview(file: LibraryFile, copy?: FileCopy) {
    if (copy?.deleted) return;
    const decision = submittedVerdict(file, copy);
    return decision
      ? reviewMap[decision.verdict]
      : withdrawnReview(file, copy)
        ? "delivered"
        : copy?.verdict === "to review"
          ? "to-review"
          : copy?.verdict;
  }
  const goalRecords =
    linkSession.goals.collection(pinSpace)?.goals ??
    linkSession.members.state?.goalRecords ??
    listGoalFixtures(
      state.startsWith("empty") ? "empty" : "default",
      canAct,
      "crew",
      reader,
    );
  const evidenceGoals = goalRecords.map((goal) =>
    goalAfterMemberChange(
      linkSession.goals.read(goal) ?? goal,
      linkSession.members.state,
      reader,
    ),
  );
  const fileEvidence = filesCheckEvidence(
    evidenceGoals,
    versions,
    linkSession.linkReports,
  );
  const proofGoals = new Map(
    evidenceGoals.map(({ key, title }) => [key, title]),
  );
  const proofFiles = new Map<
    string,
    (typeof fileEvidence.associations)[number][]
  >();
  for (const association of fileEvidence.associations) {
    const { fileId } = association;
    const entries = proofFiles.get(fileId);
    if (entries) entries.push(association);
    else proofFiles.set(fileId, [association]);
  }
  const pinnedRecords = linkSession.pinFileRecords(pinReader.id);
  const readablePins = savedPins.filter(
    (pin) =>
      linkSession.pins.readable(pin, pinReader) &&
      storyFilePinReadable(linkSession, pinReader.id, pin),
  );
  const pinnedExternal = new Map(
    readablePins.flatMap<
      readonly [
        string,
        {
          file?: FileViewRecord;
          card?: LinkCardRecord;
          copy?: FileCopy;
          pin: (typeof savedPins)[number];
        },
      ]
    >((pin) => {
      if (versions[pin.id] && !pin.knowledgeAttachmentHref) return [];
      const address = pin.tile?.href;
      if (pin.kind === "link" && address) {
        const card = linkSession.fileSession.links[address];
        return card
          ? [[pin.id, { pin, card, copy: undefined, file: undefined }] as const]
          : [];
      }
      if (pin.kind !== "file") return [];
      const href = address?.split(/[?#]/u)[0];
      const file = href ? pinnedRecords[href] : undefined;
      const copy = file?.versions.find(
        ({ number, deleted }) => number === pin.version && !deleted,
      );
      if (!file || !copy || file.removed) return [];
      return [[pin.id, { file, copy, pin, card: undefined }] as const];
    }),
  );
  const pinnedFiles: readonly LibraryFile[] = [
    ...allProjected.filter(
      (file) =>
        file.pinned !== undefined &&
        !pinnedExternal.has(file.id) &&
        versions[file.id]?.versions.some(
          ({ number, deleted }) => number === file.pinned && !deleted,
        ),
    ),
    ...[...pinnedExternal].flatMap<LibraryFile>(
      ([id, { file, copy, card }]) => {
        if (card) {
          return [
            {
              id,
              title: card.title,
              filename: card.title,
              kind: "link",
              task: card.task.key,
              days: copyDays(card.date, 0),
              version: 1,
              pinned: 1,
              review: "delivered",
              host: card.host,
              body: card.summary,
            },
          ];
        }
        if (!file || !copy) return [];
        return [
          {
            id,
            title: file.title,
            filename: file.filename,
            kind: file.filename.endsWith(".pdf") ? "pdf" : "document",
            task: file.task?.key ?? "",
            days: copyDays(copy.date, 0),
            version: copy.number,
            pinned: copy.number,
            review: "delivered",
            description: file.description,
            attached: file.attached ? "Knowledge" : undefined,
          },
        ];
      },
    ),
  ];
  const pinOrders = new Map(savedPins.map(({ id, order }) => [id, order]));
  function libraryCopy(
    file: LibraryFile,
    copy?: FileCopy,
    evidenceGoal?: string,
  ): FilesLibraryCopy {
    return {
      ...file,
      backsCheck: proofFiles.has(file.id),
      evidenceGoal,
      ...(copy && {
        version: copy.number,
        body: copy.deleted ? undefined : copy.source,
        days: copyDays(copy.date, file.days),
        review: copyReview(file, copy) ?? "delivered",
      }),
    };
  }
  const attachments = new Map(
    storySpaceAttachments(linkSession, pinSpace, pinReader.id).map((file) => [
      file.href,
      file,
    ]),
  );
  const attachedFiles = [...attachments.values()].flatMap<LibraryFile>(
    (file) => {
      const copy = file.versions.find(({ deleted }) => !deleted);
      return copy
        ? [
            {
              id: file.href,
              title: file.title,
              filename: file.filename,
              kind: file.filename.endsWith(".pdf") ? "pdf" : "document",
              task: "",
              days: copyDays(copy.date, 0),
              version: copy.number,
              pinned: readablePins.find(
                (pin) => pin.knowledgeAttachmentHref === file.href,
              )?.version,
              review: "delivered",
              description: file.description,
              attached: "Knowledge",
              attachmentHref: file.href,
            },
          ]
        : [];
    },
  );
  const libraryCopies = (
    preset === "pinned" ? pinnedFiles : [...projected, ...attachedFiles]
  ).map((file) => {
    const external =
      preset === "pinned" ? pinnedExternal.get(file.id) : undefined;
    const entries = external?.copy
      ? [external.copy]
      : file.attachmentHref
        ? (attachments.get(file.attachmentHref)?.versions ?? [])
        : (versions[file.id]?.versions ?? []);
    const requested =
      preset === "pinned"
        ? file.pinned
        : Object.hasOwn(reviewNames, preset)
          ? (file.submittedVersion ?? file.version)
          : file.version;
    const copy =
      preset === "pinned"
        ? entries.find(({ number }) => number === requested)
        : (entries.find(
            ({ number, deleted }) => number === requested && !deleted,
          ) ?? entries.find(({ deleted }) => !deleted));
    return libraryCopy(file, copy);
  });
  const proofCopies = new Map<string, FilesLibraryCopy>();
  for (const { goal, fileId, version, evidence } of fileEvidence.associations) {
    const file = projectedById.get(fileId);
    const copy = versions[fileId]?.versions.find(
      ({ number }) => number === version,
    );
    if (file && copy)
      proofCopies.set(
        `${goal.key}:${fileId}:${String(version)}`,
        libraryCopy({ ...file, title: evidence.name }, copy, goal.key),
      );
  }
  function libraryScope(filters: FilterSelections) {
    const copies = filters.evidence?.includes("any")
      ? [...proofCopies.values()]
      : libraryCopies;
    return copies.filter(
      (file) =>
        (!selection.task || file.task === selection.task) &&
        (preset === "all" ||
          (preset === "pinned"
            ? file.pinned !== undefined &&
              (!file.evidenceGoal || file.pinned === file.version)
            : preset === "links"
              ? file.kind === "link"
              : file.review === preset)) &&
        !!searchMatch(file, query),
    );
  }
  const filterScope = libraryScope(filters);
  const evidenceFilter = filters.evidence?.includes("any");
  const results = filterScope
    .filter((file) => matches(file, filters))
    .sort((a, b) =>
      preset === "pinned"
        ? (pinOrders.get(a.id) ?? 0) - (pinOrders.get(b.id) ?? 0)
        : (sorting === "match"
            ? (searchMatch(b, query)?.rank ?? 0) -
              (searchMatch(a, query)?.rank ?? 0)
            : 0) || (sorting === "oldest" ? b.days - a.days : a.days - b.days),
    );
  const groups = new Map<string, FilesLibraryCopy[]>();
  for (const file of results) {
    const id =
      preset === "pinned"
        ? "pinned"
        : file.attachmentHref
          ? "Knowledge"
          : sorting === "goal" && !query
            ? (file.evidenceGoal ?? taskOf(file).goal)
            : file.task || file.attached || "unfiled";
    const group = groups.get(id) ?? [];
    groups.set(id, [...group, file]);
  }
  const filterFields: FilterField[] = standardFields
    .slice(0, phone ? undefined : 4)
    .map((id) => ({
      id,
      label: fieldNames[id] ?? id,
      options: [
        ...new Set(filterScope.flatMap((file) => filtersFor(file)[id] ?? [])),
      ].map((value) => ({
        value,
        label:
          evidenceFilter && id === "goal"
            ? (proofGoals.get(value) ?? caption(id, value))
            : caption(id, value),
        count: filterScope.filter((file) =>
          filtersFor(file)[id]?.includes(value),
        ).length,
      })),
    }));

  function row(
    file: LibraryFile,
    version?: number,
    mark?: string,
  ): FileListRowProps {
    const external =
      preset === "pinned" ? pinnedExternal.get(file.id) : undefined;
    const copy =
      external?.copy ??
      (file.attachmentHref
        ? attachments.get(file.attachmentHref)?.versions
        : versions[file.id]?.versions
      )?.find(({ number }) => number === (version ?? file.version));
    const selectedCover = copy?.preview;
    const exactState = copyReview(file, copy);
    const exactMark = copy?.deleted
      ? "Deleted"
      : exactState &&
        (copy?.result !== undefined
          ? verdict({ ...file, review: exactState })
          : exactState === "delivered"
            ? "Delivered"
            : verdict({ ...file, review: exactState, reviewer: undefined }));
    return {
      id: file.id,
      title: file.title,
      cover: copy?.deleted
        ? { kind: file.kind }
        : selectedCover?.kind === "cover"
          ? selectedCover.file
          : {
              kind: file.kind,
              preview: file.preview,
              monogram: file.host?.[0]?.toUpperCase(),
            },
      description: [
        `Version ${String(version ?? file.version)}`,
        copy?.deleted
          ? copy.deleted.date
          : version !== undefined && version !== file.version
            ? copy?.date
            : age(file.days),
        query && searchMatch(file, query)?.line,
        state === "all-files-person-added" &&
        file.id === "partner-briefing-notes"
          ? fileAttribution(t, world.me.name)
          : undefined,
      ]
        .filter(Boolean)
        .join(" · "),
      mark: mark ?? exactMark,
      markTone:
        mark || copy?.deleted
          ? undefined
          : exactState === "accepted" ||
              exactState === "returned" ||
              exactState === "to-review"
            ? exactState
            : undefined,
      warning: !!file.access || exactState === "to-review",
      onOpen: () => {
        const href = external?.pin.tile?.href ?? file.attachmentHref;
        if (href) setDestination(href);
        else
          openFile(
            file.id,
            version ?? (copy?.deleted ? copy.number : undefined),
          );
      },
    };
  }
  const frame = {
    ...sharedFrame,
    ...currentSpaceFrame(linkSession, sharedFrame, spaceContext, reader),
    ...routedFrame,
    ...routeScope,
    viewer: profile,
  };
  function navigatePublished(href: string) {
    const target = sampleRouteAddress(webBase, href, routeScope);
    if (target) navigate(target.href);
  }
  const scope = {
    navigation: sampleNavigation(frame, navigatePublished, canAct),
    namespace: world.org.slug,
    spaceId: pinSpace,
    spaceSlug: spaceContext?.slug ?? pinSpace,
  };
  const collectionHref = allowedRouteHref(
    webBase,
    scope.navigation,
    basedRouteHref(webBase, "files", {
      namespace: scope.namespace,
      space: scope.spaceSlug,
    }),
    "files",
    { spaceId: pinSpace },
  );
  const library: FilesPageViewProps["library"] =
    (mode && {
      ...scope,
      display: mode,
      phone,
      search: query,
      onSearch: setSearch,
      filters,
      onFilters: updateFilters,
      fields: filterFields,
      filterCount: (value) =>
        libraryScope(value).filter((item) => matches(item, value)).length,
      phoneFiltersOpen: phoneFiltersOpen,
      preset,
      onPreset: (next) => {
        address({ preset: next });
        setLimit(8);
      },
      order: sorting,
      onOrder: (next) => {
        address({ order: next });
      },
      resultCount: `${results.length.toLocaleString()} ${results.length === 1 ? "item" : "items"}`,
      groups: [...groups].slice(0, limit).map(([id, entries]) => {
        const first = requiredFixture(entries[0], "Files result group");
        const task = taskOf(first);
        const groupByGoal = sorting === "goal" && !query;
        const pending = entries.filter(
          (file) => file.review === "to-review",
        ).length;
        return {
          id,
          title:
            id === "pinned"
              ? "Pinned files and links"
              : first.attachmentHref
                ? id
                : groupByGoal
                  ? (evidenceFilter && proofGoals.get(id)) || goals[id] || id
                  : task.title,
          byline: id !== "pinned" && !first.attachmentHref && !groupByGoal && (
            <span className={css.actor}>
              {author(task.agent)}
              <span>for {task.sponsor}</span>
            </span>
          ),
          summary: [
            pending ? `Version ${String(first.version)} to review` : undefined,
            `${String(entries.length)} files`,
            pending ? `${String(pending)} to review` : undefined,
          ]
            .filter(Boolean)
            .join(" · "),
          rows: (showGroups[id] ? entries : entries.slice(0, 5)).map(
            (file) => ({
              ...row(file, file.version),
              id: file.evidenceGoal
                ? `${file.evidenceGoal}:${file.id}:${String(file.version)}`
                : file.id,
            }),
          ),
          more:
            !showGroups[id] && entries.length > 5
              ? {
                  label: `Show all ${String(entries.length)}`,
                  show: () => {
                    setShowGroups((current) => ({ ...current, [id]: true }));
                  },
                }
              : undefined,
        };
      }),
      matches: query
        ? [...groups].slice(0, limit).map(([id, entries]) => ({
            id,
            title:
              id === "pinned"
                ? "Pinned files and links"
                : entries[0]?.attachmentHref
                  ? id
                  : taskOf(requiredFixture(entries[0], "Files result group"))
                      .title,
            count: String(entries.length),
          }))
        : undefined,
      onClear: () => {
        address({ query: "", order: undefined, preset: "all" });
        setLocalFilters({});
        setPhoneFiltersOpen(false);
        setLimit(8);
      },
      heading: mode !== "search",
      searchInPage: mode === "search",
      onCopy: () => {
        const path = basedRouteHref(webBase, "files", {
          namespace: scope.namespace,
          space: scope.spaceSlug,
        });
        if (path) void clipboard.copy(new URL(path, sampleBases.web).href);
      },
      more:
        groups.size > limit
          ? {
              label: "Show more",
              show: () => {
                setLimit((current) => current + 8);
              },
            }
          : undefined,
    }) ||
    undefined;

  const records: readonly FileViewRecord[] = allProjected.map((file) => {
    const stored = requiredFixture(versions[file.id], file.id);
    const existing = landedFile(file, landed);
    const task = taskOf(file);
    const fileProofs = proofFiles.get(file.id) ?? [];
    const proofGoal = fileProofs[0]?.goal;
    const scopedProofs = fileProofs.filter(({ goal }) => goal === proofGoal);
    const catalogChecks = stored.versions.some(
      ({ checkIds, checkLink }) =>
        checkIds !== undefined || checkLink !== undefined,
    );
    const recordGoal = file.kind === "link" ? undefined : proofGoal;
    const goalTitle = recordGoal?.title ?? goals[task.goal];
    const pin = pins[file.id];
    const current = stored.versions.find(
      (item) => item.number === file.version,
    );
    const remaining = stored.versions.filter((item) => !item.deleted);
    const ordered = current?.deleted
      ? [...remaining, ...stored.versions.filter((item) => item.deleted)]
      : stored.versions;
    return {
      ...existing,
      id: file.id,
      filename: file.filename,
      title: file.title,
      href: scopedFileHref(file),
      kind: existing?.kind ?? fileType[file.kind],
      description: file.description,
      role: file.role ? "Supporting" : undefined,
      task: file.task
        ? {
            key: file.task,
            title: task.title,
            href: `${spaceHref}/tasks/${file.task}`,
            reviewHref: `${spaceHref}/tasks/${file.task}?view=review`,
            sponsor: task.sponsor,
          }
        : undefined,
      goal: goalTitle
        ? {
            id: recordGoal?.id,
            title: goalTitle,
            href: `${spaceHref}/goals/${recordGoal?.key ?? task.goal}`,
          }
        : undefined,
      versions: ordered.map((copy) => {
        const verified = scopedProofs.filter(
          ({ version }) => version === copy.number,
        );
        const recordCopy = catalogChecks
          ? { ...copy, checkIds: verified.map(({ check }) => check.id) }
          : copy;
        const decision =
          copy.result === undefined
            ? undefined
            : resultHistory?.[`${crewAddress}/tasks/${file.task}`]?.[
                copy.result
              ]?.decision;
        return decision && !copy.deleted
          ? {
              ...recordCopy,
              verdict: versionVerdict(reviewMap[decision.verdict]),
            }
          : recordCopy;
      }),
      pins:
        pin !== undefined
          ? [
              {
                version: pin.version,
                by: pin.by,
                place: "Overview and Files",
              },
            ]
          : undefined,
      preview:
        current?.preview?.kind === "cover" &&
        current.preview.file.preview === "scanning"
          ? "preparing"
          : undefined,
      ...stored.details,
      ...(catalogChecks && {
        checks: [
          ...new Map(
            scopedProofs.map(({ check }) => [check.id, check]),
          ).values(),
        ],
      }),
    };
  });
  function currentResultTask(key: string) {
    const addressed = spaceTaskAt(
      crewAddress + "/tasks/" + key,
      authority,
      raw.map(({ record }) => record),
    );
    return (
      addressed && projectSpaceTask(linkSession, addressed.task, authority)
    );
  }
  const selected = projectedById.get(selectedId);
  const selectedCopy =
    selected &&
    versions[selected.id]?.versions.find(
      ({ number }) => number === (selectedVersion ?? selected.version),
    );
  const selectedTask = selected && currentResultTask(selected.task);
  const mayReviewSelected =
    selectedTask &&
    selectedCopy?.result !== undefined &&
    selectedCopy.result === selectedTask.version &&
    reviewPermissions(selectedTask, authority).mayReview;
  const linkedCheck =
    selectedCopy &&
    proofFiles
      .get(selectedId)
      ?.find(({ version }) => version === selectedCopy.number);
  const link =
    selected?.kind === "link" &&
    selected.host &&
    selectedCopy &&
    !selectedCopy.deleted
      ? {
          id: selected.id,
          recordHref: scopedFileHref(selected),
          version: selectedCopy.number,
          title: selected.title,
          host: selected.host,
          href: `https://${selected.host}/${selected.id}`,
          source: selected.host,
          kind: "Link",
          author: selectedCopy.author,
          sponsor: taskOf(selected).sponsor,
          date: selectedCopy.date,
          summary: selected.description ?? selected.title,
          status: "Recorded link",
          access: fileAccessWords(selected.access ?? { kind: "unknown" }),
          check: linkedCheck
            ? {
                title: linkedCheck.check.title,
                href: routePath("goal", {
                  namespace: world.org.slug,
                  space: scope.spaceSlug,
                  key: linkedCheck.goal.key,
                }),
              }
            : undefined,
          task: {
            key: selected.task,
            title: taskOf(selected).title,
            href: `${spaceHref}/tasks/${selected.task}`,
          },
          sampleCopy: selectedCopy.source
            ? selectedCopy.source.split("\n")
            : [],
          reporters: (linkSession.linkReports[selected.id] ?? []).map(
            (name) => ({
              id:
                name === reader
                  ? pinReader.id
                  : (world.people.find((person) => person.name === name)?.id ??
                    name),
              name,
            }),
          ),
        }
      : undefined;

  function onFileAddress(next: FileAddress) {
    address({
      record: next.record,
      version: next.version === undefined ? undefined : String(next.version),
      compare: next.compare?.join(".."),
    });
  }
  function fileAction(
    file: FileViewRecord,
    act: FileAction,
    words: string,
    subject: FileActionSubject,
  ): FileActionResult {
    const refusal = { kind: "refused" } as const;
    if (
      subject.namespace !== scope.namespace ||
      subject.spaceId !== scope.spaceId ||
      subject.recordId !== file.id ||
      ("version" in act && subject.version !== act.version) ||
      !(act.kind === "delete" ? canDelete : canEdit) ||
      !(file.id in versions)
    )
      return refusal;
    if (act.kind === "delete" || act.kind === "restore") {
      const active = linkSession.readCatalog() ?? openingCatalog;
      const item = active.versions[subject.recordId];
      const chosen = item?.versions.find(
        ({ number }) => number === act.version,
      );
      if (
        !item ||
        item.details?.removed ||
        !chosen ||
        chosen.deleted ||
        (act.kind === "delete" && !words.trim())
      )
        return refusal;
      if (
        act.kind === "restore" &&
        catalogUsage(active).total + chosen.bytes >
          (active.limits.cap ?? Infinity)
      ) {
        setLimitWarning(true);
        return {
          kind: "refused",
          message: "There isn’t room to restore this version.",
        };
      }
      setLimitWarning(false);
      const restoredVersion =
        act.kind === "restore"
          ? Math.max(...item.versions.map(({ number }) => number)) + 1
          : undefined;
      const changed = updateCatalog("versions", (current) => {
        const item = current[file.id];
        if (!item || item.details?.removed) return current;
        const selected = item.versions.find(
          (copy) => copy.number === act.version,
        );
        if (!selected) return current;
        if (act.kind === "delete") {
          if (!words.trim() || selected.deleted) return current;
          const newest = item.versions.find(
            (copy) => copy.number !== act.version && !copy.deleted,
          );
          return {
            ...current,
            [file.id]: {
              ...item,
              record:
                item.record.version === act.version && newest
                  ? {
                      ...item.record,
                      version: newest.number,
                      submittedVersion:
                        item.record.submittedVersion ?? item.record.version,
                    }
                  : item.record,
              versions: item.versions.map((copy) =>
                copy.number === act.version
                  ? {
                      ...copy,
                      deleted: { by: reader, date: "Nov 25", reason: words },
                    }
                  : copy,
              ),
            },
          };
        }
        if (selected.deleted) return current;
        return {
          ...current,
          [file.id]: restoreCatalogCopy(item, selected, reader, "Nov 25"),
        };
      });
      if (!changed) return refusal;
      if (act.kind === "delete") {
        if (item.record.kind !== "link")
          linkSession.pins.forget(physicalFilePin(file, chosen, pinSpace));
        else if (
          link &&
          item.versions.every(
            (copy) => copy.deleted || copy.number === act.version,
          )
        )
          linkSession.pins.forget(linkPin(link, file.id, spaceHref, pinSpace));
      }
      if (restoredVersion !== undefined)
        address({
          record: file.id,
          version: String(restoredVersion),
          compare: "",
        });
      setReceipt(
        act.kind === "restore"
          ? "Restored as a new version"
          : "Version deleted",
      );
    } else return refusal;
    setDialog(undefined);
  }
  const [compareFrom, compareTo, extraCompare] =
    selection.compare?.split("..").map(Number) ?? [];
  const comparison =
    compareFrom !== undefined &&
    compareTo !== undefined &&
    extraCompare === undefined &&
    Number.isSafeInteger(compareFrom) &&
    Number.isSafeInteger(compareTo)
      ? ([compareFrom, compareTo] as const)
      : undefined;
  const unavailableRecord = Boolean(
    recordAddress && !catalogueAddress(recordAddress.href),
  );
  const showFile = selectedId || unavailableRecord;
  const file: FilesPageViewProps["file"] = showFile
    ? {
        ...scope,
        phone,
        state: unavailableRecord
          ? "unknown"
          : state === "offline" && !recovered
            ? "offline"
            : "ready",
        blockedReason: spaceContext?.archived
          ? "This space is archived."
          : undefined,
        address: {
          record: selectedId,
          version: selectedVersion,
          compare: comparison,
        },
        files: records.map((record) =>
          record.id === selectedId
            ? sampleFileComparison(record, comparison)
            : record,
        ),
        link,
        mayReportLink: canAct,
        namespaceId: world.org.id,
        viewer: reader,
        viewerId: pinReader.id,
        permissions: {
          review: Boolean(mayReviewSelected),
          restore: canEdit && !selected?.draft,
          delete: canDelete,
        },
        origin: collectionHref
          ? { label: "Back to Files", onBack: close }
          : recordAddress && {
              label: "Back to previous page",
              onBack: recordAddress.onBack,
            },
        onNavigate: navigatePublished,
        onAddress: onFileAddress,
        onDialog: setDialog,
        dialog,
        onRetry: () => {
          setRecovered(true);
        },
        onBack: close,
        onDownload: (_file, copy) => {
          const destination = URL.createObjectURL(
            new Blob([copy.source ?? _file.title], { type: "text/plain" }),
          );
          const a = document.createElement("a");
          a.href = destination;
          a.download = _file.filename;
          a.click();
          URL.revokeObjectURL(destination);
        },
        copyHref:
          selected &&
          scopedFileHref(selected) +
            (selectedVersion === undefined
              ? ""
              : `?v=${String(selectedVersion)}`),
        onAction: fileAction,
        pinFor: (target) =>
          recordPinControls({
            pins: linkSession.pins,
            record:
              target.kind === "file"
                ? physicalFilePin(target.file, target.copy, pinSpace)
                : linkPin(target.link, selectedId, spaceHref, pinSpace),
            reader: pinReader,
            access: pinAccess,
            fallback: catalogPinSeed(catalog, pinSpace),
          }),
        onReportLink: (reported, subject): FileActionResult => {
          if (
            !canAct ||
            !link ||
            !selected ||
            subject.namespace !== scope.namespace ||
            subject.namespaceId !== world.org.id ||
            subject.spaceId !== scope.spaceId ||
            subject.recordId !== link.id ||
            subject.version !== link.version
          )
            return { kind: "refused" };
          const current = (linkSession.readCatalog() ?? openingCatalog)
            .versions[selected.id];
          if (
            !current ||
            current.details?.removed ||
            !current.versions.some(
              (copy) => copy.number === subject.version && !copy.deleted,
            )
          )
            return { kind: "refused" };
          const changed = linkSession.updateLinkReports((current) => {
            if ((current[selected.id] ?? []).includes(reader) === reported)
              return current;
            const names = (current[selected.id] ?? []).filter(
              (name) => name !== reader,
            );
            return {
              ...current,
              [selected.id]: reported ? [...names, reader] : names,
            };
          });
          return changed ? undefined : { kind: "refused" };
        },
        receipt: limitWarning
          ? "New files stop at 120 GB, Rowanfield’s storage limit."
          : undefined,
      }
    : undefined;

  const resultGroups = new Map<string, LibraryFile[]>();
  for (const file of projected) {
    if (!file.task || file.parent || file.draft) continue;
    const group = resultGroups.get(file.task) ?? [];
    resultGroups.set(file.task, [...group, file]);
  }
  const roots = [...resultGroups.values()]
    .flatMap((files) => {
      const root =
        files.find(({ id }) => id === "press") ??
        files.find(({ role }) => role !== "supporting");
      return root ? [root] : [];
    })
    .sort((a, b) => a.days - b.days);
  const reviewRoot = reviewKey
    ? (resultGroups
        .get(reviewKey)
        ?.find(
          (file) => file.review === "to-review" && file.role !== "supporting",
        ) ??
      resultGroups.get(reviewKey)?.find((file) => file.reviewer) ??
      resultGroups.get(reviewKey)?.[0])
    : undefined;
  const group = reviewRoot ? (resultGroups.get(reviewRoot.task) ?? []) : [];
  const reviewActor = reviewRoot && taskOf(reviewRoot);
  const resultTask = reviewRoot && currentResultTask(reviewRoot.task);
  const reviewVersion = resultTask?.version;
  const reviewRecord =
    resultTask?.href && reviewVersion !== undefined
      ? resultHistory?.[resultTask.href]?.[reviewVersion]
      : undefined;
  const reviewed = reviewRecord?.decision;
  const exactTests =
    reviewRecord?.tested ??
    (reviewRoot?.task === "T-19" && reviewVersion === 2
      ? faqTested
      : undefined);
  const currentTask = resultTask;
  const permissions = currentTask && reviewPermissions(currentTask, authority);
  const canVerdict = !!permissions?.mayReview;
  const submittedCopy =
    reviewRoot &&
    versions[reviewRoot.id]?.versions.find(
      ({ number }) =>
        number === (reviewRoot.submittedVersion ?? reviewRoot.version),
    );
  const wasWithdrawn =
    taskReviewWasWithdrawn(currentTask) ||
    Boolean(reviewRoot && withdrawnReview(reviewRoot, submittedCopy));
  const review: FileReview | undefined =
    reviewRoot && reviewActor && currentTask && reviewVersion
      ? {
          key: reviewRoot.task,
          title: reviewActor.title,
          request: reviewed
            ? "Reviewed"
            : wasWithdrawn
              ? "Review withdrawn"
              : currentTask.status === "to review"
                ? currentTask.waiter === reader
                  ? "Waiting on you"
                  : `${currentTask.waiter ?? "Reviewer"} reviews`
                : verdict(reviewRoot),
          byline: (
            <span className={css.actor}>
              {author(reviewActor.agent)} · Version {reviewVersion} ·{" "}
              {age(
                submittedCopy
                  ? copyDays(submittedCopy.date, reviewRoot.days)
                  : reviewRoot.days,
              )}{" "}
              ago
            </span>
          ),
          summary:
            reviewRoot.task === "T-19"
              ? "Check answers 4 and 9 against the plan sheet before support uses them."
              : (reviewRoot.description ?? reviewRoot.title),
          count: `${String(group.length)} files`,
          version: reviewVersion,
          tested: exactTests?.length
            ? {
                checks: {
                  passed: exactTests.filter(({ state }) => state === "passed")
                    .length,
                  total: exactTests.length,
                  claimed: exactTests.filter(({ state }) => state === "claimed")
                    .length,
                },
              }
            : undefined,
          evidence:
            reviewRoot.task === "T-19"
              ? {
                  title: "Crew and Fleet plan sheet",
                  href:
                    routePath("file", {
                      namespace: world.org.slug,
                      space: scope.spaceSlug,
                      path: "T-40/crew-plan-limits.xlsx",
                    }) + "?v=2",
                }
              : undefined,
          files: group.map((item) =>
            row(item, item.submittedVersion ?? item.version),
          ),
          asker: reviewActor.agent,
          outcome: reviewed
            ? `${reviewMap[reviewed.verdict][0]?.toUpperCase() ?? ""}${reviewMap[reviewed.verdict].slice(1)} version ${String(reviewVersion)}${reviewed.reason ? " · " + reviewed.reason : ""}`
            : !canVerdict &&
                currentTask.status === "to review" &&
                reviewRoot.reviewer !== reader
              ? `${reviewRoot.reviewer ?? "Priya Nair"} can review this result.`
              : undefined,
          onVerdict: canVerdict
            ? (verb, reason) => {
                recordSpaceVerdict(
                  linkSession,
                  resultTask,
                  authority,
                  verb,
                  reviewVersion,
                  reason,
                );
              }
            : undefined,
          canAccept: Boolean(permissions?.mayAccept),
          canRequestChanges: canVerdict && currentTask.status !== "returned",
        }
      : undefined;
  const reviewWaitDays = (file: LibraryFile) => {
    const version = file.submittedVersion ?? file.version;
    const copy = versions[file.id]?.versions.find(
      ({ number }) => number === version,
    );
    return copy ? copyDays(copy.date, file.days) : file.days;
  };
  const reviewQueue = [...resultGroups.values()]
    .flatMap((items) => {
      const requested = items.find(
        (file) => file.review === "to-review" && file.role !== "supporting",
      );
      return requested ? [requested] : [];
    })
    .sort((a, b) => reviewWaitDays(b) - reviewWaitDays(a));
  const pending = reviewQueue.filter((file) => file.reviewer === reader);
  const onlyFiles = projected.filter(({ kind }) => kind !== "link").length;
  const linkCount = projected.length - onlyFiles;

  function tile(file: LibraryFile): FileShelfItem {
    const task = taskOf(file);
    const copy = versions[file.id]?.versions.find(
      ({ number }) => number === (file.pinned ?? file.version),
    );
    return {
      id: file.id,
      title: file.title,
      preview:
        deletedCopyPreview(file.filename, copy) ??
        copy?.preview ??
        resultThumbnail({ ...file, version: copy?.number }),
      author: author(
        copy?.author.name ?? task.agent,
        copy?.author.harness ?? task.vendor,
      ),
      state: copy?.deleted
        ? "Deleted"
        : submittedVerdict(file, copy)?.verdict === "accepted"
          ? "Accepted"
          : copy?.verdict === "to review" && !withdrawnReview(file, copy)
            ? "To review"
            : undefined,
      stateTone: copy?.deleted
        ? undefined
        : submittedVerdict(file, copy)?.verdict === "accepted"
          ? "accepted"
          : copy?.verdict === "to review" && !withdrawnReview(file, copy)
            ? "to-review"
            : undefined,
      note:
        file.pinned && file.pinned < file.version
          ? `Version ${String(file.version)} is newer`
          : undefined,
      onOpen: () => {
        openFile(file.id, file.pinned);
      },
    };
  }

  const reviewShelf = {
    summary: reviewQueue.length
      ? `${String(pending.length)} wait on you · oldest ${age(Math.max(...reviewQueue.map(reviewWaitDays)))}`
      : undefined,
    rows: reviewQueue.map((file) => {
      const version = file.submittedVersion ?? file.version;
      const copy = versions[file.id]?.versions.find(
        ({ number }) => number === version,
      );
      const task = taskOf(file);
      return {
        ...row(file, version),
        title: file.task === "T-76" ? "Crew training" : file.title,
        description: author(
          copy?.author.name ?? task.agent,
          copy?.author.harness ?? task.vendor,
        ),
        reviewAge: age(reviewWaitDays(file)),
        mark: undefined,
        onOpen: () => {
          openReview(file.task);
        },
      };
    }),
    cards: reviewQueue.map((file) => ({
      ...tile(file),
      title: file.task === "T-76" ? "Crew training" : file.title,
      state: undefined,
      reviewAge: age(reviewWaitDays(file)),
      onOpen: () => {
        openReview(file.task);
      },
    })),
  };
  const furtherEmpty = state === "further-empty";
  const widgetData: FilesPageViewProps["widgetData"] = {
    isLead,
    prompt: canAct ? prompt : undefined,
    pins: overviewCatalogPins(
      { id: pinSpace, name: spaceName, href: spaceHref },
      readablePins.filter((pin) => pin.kind === "file" || pin.kind === "link"),
      catalog,
      pinnedRecords,
    ),
    access: projected
      .filter(({ access }) => access)
      .sort(
        (a, b) =>
          Number(a.access?.kind === "unknown") -
            Number(b.access?.kind === "unknown") || a.days - b.days,
      )
      .slice(0, 4)
      .map((file) => ({
        id: file.id,
        title: file.title,
        note: file.access && fileAccessWords(file.access),
        open: () => {
          openFile(file.id);
        },
      })),
    evidence: fileEvidence.widget,
    storage: {
      orgName,
      usage: {
        usedGb: storage,
        limitGb: limits.cap && limits.cap / gigabyte,
      },
      breakdowns: [
        {
          spaceIds: ["crew"],
          label: spaceName,
          totalGb: here / gigabyte,
          parts: storageParts,
        },
      ],
      projection: state === "storage-trend" ? storageTrend(storage) : undefined,
      onTrimOlderVersions: canDelete
        ? () => {
            setTrimOpen(true);
          }
        : undefined,
      trimDisabled: !eligible.length,
    },
    accepted: furtherEmpty
      ? []
      : acceptedLately(projected).map((result) => {
          const top = result.files[0];
          return top
            ? {
                ...result,
                onOpen: () => {
                  openFile(top.id);
                },
              }
            : result;
        }),
    byGoal: furtherEmpty ? [] : fileGoals(projected, evidenceGoals),
    since: furtherEmpty ? { goals: [], newest: [] } : sinceYouLooked(projected),
    drafts: furtherEmpty
      ? []
      : fileDrafts(projected).map((draft) => ({
          ...draft,
          onOpen: () => {
            openFile(draft.id);
          },
        })),
    recent: furtherEmpty
      ? []
      : recentFiles(projected, reader).map((file) => ({
          ...file,
          onOpen: () => {
            openFile(file.id);
          },
        })),
    kinds: furtherEmpty ? [] : fileKinds(projected),
    largest: furtherEmpty
      ? []
      : largestFiles(catalog, pins).map((file) => ({
          ...file,
          onOpen: () => {
            openFile(file.id);
          },
        })),
  };
  const widgets = Object.fromEntries(
    Object.entries(widgetNames).map(([key, title]) => {
      const id = key as WidgetKey;
      const homeKind = (
        {
          latest: "results",
          review: "review-files",
          access: "cant-open",
          storage: "storage",
          evidence: "evidence",
          pinned: undefined,
          "accepted-lately": undefined,
          "by-goal": undefined,
          "since-you-looked": undefined,
          drafts: undefined,
          "recent-files": undefined,
          kinds: undefined,
          largest: undefined,
        } as const
      )[id];
      const actions: Record<
        WidgetKey,
        | {
            selection?: FileStorySelection;
            filters?: FilterSelections;
            seeAll?: boolean;
          }
        | undefined
      > = {
        latest: { filters: { role: ["requested"] } },
        review: { selection: { preset: "to-review" } },
        access: { filters: { kind: ["links"], access: ["problem"] } },
        pinned: { selection: { preset: "pinned" } },
        evidence: {
          filters: { evidence: ["any"] },
          selection: { order: "goal" },
        },
        storage: {},
        "accepted-lately": { filters: { review: ["accepted"] } },
        "by-goal": { selection: { order: "goal" } },
        "since-you-looked": undefined,
        drafts: undefined,
        "recent-files": undefined,
        kinds: {},
        largest: undefined,
      };
      const action = actions[id];
      return [
        key,
        {
          name: title,
          icon: icons[id],
          onOpen: action
            ? () => {
                address({
                  library: "panel",
                  preset: "all",
                  record: "",
                  review: "",
                  order: undefined,
                  ...action.selection,
                });
                setLocalFilters(action.filters ?? {});
                setPhoneFiltersOpen(false);
              }
            : undefined,
          onRetry:
            id === failed
              ? () => {
                  setFailed(undefined);
                }
              : undefined,
          onAddToHome:
            canAct && homeKind
              ? () => {
                  addSpaceWidgetToHome(linkSession, homeKind, "crew");
                  setReceipt(`${title} added to my Home`);
                }
              : undefined,
        } satisfies FilesWidget,
      ];
    }),
  );
  const latestResults: LatestResult[] = roots.map((file) => {
    const task = taskOf(file);
    const version = file.submittedVersion ?? file.version;
    const copy = versions[file.id]?.versions.find(
      ({ number }) => number === version,
    );
    const identity = spaceActor(copy?.author.name ?? task.agent);
    const days = copy ? copyDays(copy.date, file.days) : file.days;
    return {
      id: file.id,
      taskKey: file.task,
      title: task.title,
      href: scopedFileHref(file) + "?v=" + String(version),
      space: { id: "crew", name: spaceName },
      goal: goals[task.goal] ?? "",
      agent: identity.kind === "agent" ? identity.agent : { name: task.agent },
      file: {
        name: file.title,
        kind: fileType[file.kind],
        facts: "",
        preview: copy?.preview ?? resultThumbnail({ ...file, version }),
      },
      review:
        file.review === "to-review" ||
        file.review === "accepted" ||
        file.review === "returned" ||
        file.review === "declined"
          ? file.review
          : "delivered",
      waitsOnId: file.reviewer,
      age: age(days),
      ageMinutes: days * 24 * 60,
      deliveredOn: new Date(Date.UTC(2026, 10, 25 - days))
        .toISOString()
        .slice(0, 10),
    };
  });
  const historicalArrivals = arrivals.map((count, index) => {
    const date = new Date(Date.UTC(2026, 10, 25 - 29 + index))
      .toISOString()
      .slice(0, 10);
    return {
      date,
      spaceId: "crew",
      count,
    };
  });
  const closeEdit = () => {
    address({ layout: "saved" });
    setConflict(false);
    setGalleryOpen(false);
  };
  const saveLayout = (next: readonly PageWidget[]) => {
    setItems(next);
    closeEdit();
    setReceipt("Saved. Everyone in this space sees this layout.");
  };
  const editor: FilesPageViewProps["layout"]["editor"] =
    revisionMode === "edit" && canEdit
      ? {
          cancel: closeEdit,
          save: (next) => {
            if (state === "layout-race" || state === "conflict")
              setConflict(true);
            else saveLayout(next);
          },
          gallery: {
            open: galleryOpen,
            onOpenChange: setGalleryOpen,
            onAdded: (kind) => {
              const title =
                (widgetNames as Partial<Record<string, string>>)[kind] ?? kind;
              setReceipt(`${title} added`);
            },
          },
          conflict: conflict
            ? {
                title: "Priya changed the layout 2 minutes ago",
                dismiss: () => {
                  setConflict(false);
                },
                latest: () => {
                  setItems(otherOrder);
                  closeEdit();
                },
                overwrite: saveLayout,
              }
            : undefined,
        }
      : undefined;
  const count = eligible.length;
  const planId = eligible
    .map(({ id, number }) => `${id}:${String(number)}`)
    .join("/");
  const trim: FilesPageViewProps["trim"] =
    trimOpen && canDelete
      ? {
          presentation: phone ? "sheet" : "dialog",
          tone: "danger",
          variant: "required-reason",
          planId,
          title: "Trim older versions in " + spaceName,
          description:
            "Deletes superseded versions that no check, result or pin uses.",
          confirmLabel: `Trim ${String(count)} ${count === 1 ? "version" : "versions"}`,
          blockedLabel: `Trim ${String(count)} ${count === 1 ? "version" : "versions"}`,
          cancelLabel: "Keep everything",
          reasonFilled: !!trimNote.trim() && count > 0,
          consequences: (
            <>
              <p>
                <strong>
                  {count} versions in{" "}
                  {new Set(eligible.map(({ id }) => id)).size} files ·{" "}
                  {trimSize}
                </strong>
              </p>
              <p>
                Kept: {protectedCopies.filter((copy) => copy.check).length} back
                checks · {protectedCopies.filter((copy) => copy.result).length}{" "}
                are in results ·{" "}
                {protectedCopies.filter((copy) => copy.pin).length} are pinned
              </p>
              <p>
                Each deleted version keeps who trimmed it, when, and the reason.
              </p>
            </>
          ),
          reason: (
            <Field>
              <FieldLabel htmlFor="trim-reason">Reason (required)</FieldLabel>
              <Input
                id="trim-reason"
                placeholder="For example: old drafts"
                value={trimNote}
                onChange={(event) => {
                  setTrimNote(event.currentTarget.value);
                }}
              />
              <FieldDescription>Add a reason to trim.</FieldDescription>
            </Field>
          ),
          onOpenChange: (open) => {
            if (!open) {
              setTrimOpen(false);
              setTrimNote("");
            }
          },
          onConfirm: (target): FileActionResult => {
            if (
              !trimNote.trim() ||
              !eligible.length ||
              target.namespace !== scope.namespace ||
              target.spaceId !== scope.spaceId ||
              target.planId !== planId
            )
              return { kind: "refused" };
            updateCatalog("versions", (current) =>
              Object.fromEntries(
                Object.entries(current).map(([id, item]) => [
                  id,
                  {
                    ...item,
                    versions: item.versions.map((copy) =>
                      eligible.some(
                        (entry) =>
                          entry.id === id && entry.number === copy.number,
                      )
                        ? {
                            ...copy,
                            deleted: {
                              by: reader,
                              date: "Nov 25",
                              reason: trimNote.trim(),
                            },
                          }
                        : copy,
                    ),
                  },
                ]),
              ),
            );
            setReceipt(`Trimmed ${String(count)} versions · freed ${trimSize}`);
            setTrimOpen(false);
            setTrimNote("");
            return undefined;
          },
        }
      : undefined;
  const view: FilesPageViewProps = {
    ...scope,
    storageFooter,
    trim,
    onRetry: () => {
      setRecovered(true);
    },
    reviewQueue: {
      ...reviewShelf,
      taskByFile: Object.fromEntries(
        reviewQueue.map((file) => [file.id, file.task]),
      ),
      waitMinutesByFile: Object.fromEntries(
        reviewQueue.map((file) => [file.id, reviewWaitDays(file) * 1440]),
      ),
    },

    phone,
    state:
      spaceContext?.deleted || (reviewKey && !reviewRoot)
        ? "unknown"
        : addressState(state),
    notice: sampleSpaceNotice(state, {
      retry: () => {
        setRecovered(true);
      },
      recovered,
    }),
    count: projected.length
      ? `${onlyFiles.toLocaleString()} files · ${String(linkCount)} links · ${String(projected.filter(({ updated }) => updated).length)} new`
      : "",
    search: query,
    onSearch: setSearch,
    layout: {
      items,
      editor,
      onEdit:
        canEdit && !query
          ? () => {
              address({ layout: "edit" });
            }
          : undefined,
    },
    widgets,
    widgetData,
    latest: projected.length
      ? {
          results: latestResults,
          historicalArrivals,
          today: "2026-11-25",
          readerId: reader,
          onOpenResult: (result) => {
            openReview(result.taskKey);
          },
        }
      : undefined,
    library,
    file,
    review,
    onLibrary: () => {
      address({ library: "panel" });
    },
    onClose: close,
    onBack: () => {
      setDestination(spacesAddress);
    },
    receipt,
  };
  const available = view.state === "ready" || view.state === "loading";
  if (destination)
    return (
      <SpaceStoryDestination
        readerState={state}
        session={linkSession}
        href={destination}
        phone={phone}

        onBack={() => {
          setDestination(undefined);
        }}
        navigate={setDestination}
        readOnly={!canAct && !spaceContext?.archived}
      />
    );
  return (
    <SpaceStoryLinks navigate={setDestination}>
      <SampleAppFrame
        origin={{ session: linkSession, access, phone }}
        {...frame}

        area="spaces"
        spaceId={available ? "crew" : undefined}
        section={available && collectionHref ? "files" : undefined}
        spacePageLayout={available}
        breadcrumb={
          available
            ? {
                ancestors: [{ label: spaceName, href: spaceHref }],
                current: "Files",
              }
            : undefined
        }

        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onNavigate={navigate}
        onSignOut={() => {
          setDestination(routePath("sign_in"));
        }}
      >
        {
          <>
            {file && !collectionHref ? (
              <FileView {...file} />
            ) : (
              <FilesPageView {...view} />
            )}
            {clipboard.fallback}
          </>
        }
      </SampleAppFrame>
    </SpaceStoryLinks>
  );
}

export const PinnedSpaceFilesStory = withStoryPins(SpaceFilesStory);
