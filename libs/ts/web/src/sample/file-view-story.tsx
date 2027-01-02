"use client";

import { matchRoute, routePath } from "../routes";
import { FrameWebBase } from "../shell/app-frame";
import {
  intersectSampleRouteScope,
  sampleRouteAddress,
  SampleRouteScope,
} from "./sample-destination";
import { isPlainLinkClick } from "../shell/route-navigation";
import { sampleNavigation } from "./frame";
import type { FileActionSubject } from "../views/spaces/files/file-view/file-view";
import type { FileActionResult } from "../views/spaces/files/file-view/file-view-activity";

import type { LinkCardRecord } from "../views/spaces/files/link-card/link-card-view";
import {
  colleaguePin,
  recordPinControls,
  storyPinReader,
  usePinAccess,
  useStoryPins,
  withStoryPins,
} from "./story-pin-controls";
import { physicalFilePin, linkPin, storyLinkHref } from "./story-pin-records";
import {
  SpaceStoryDestination,
  SpaceStoryLinks,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import { arranged, widget } from "./space-overview-data";
import { useRoutedSpaceFrame } from "./space-story-route";
import { DirectoryStory } from "./directory-story";
import {
  changeMemberResults,
  currentSpaceAccess,
  goalAfterMemberChange,
  goalOwnershipOffer,
  goalOwnershipCandidates,
  offerGoalOwnership,
  recordGoalMembershipEffects,
  taskAfterAnswers,
  taskAfterMemberChange,
  taskAnswerControls,
  taskWaitingDelta,
  useMemberSession,
  type MemberSession,
  type SpaceAccess,
} from "./space-access";
import { TasksListStory } from "./tasks-list-story";
import { useSpaceMenu } from "./space-menu";

import { requiredFixture } from "./required-fixture";

import { Button } from "@lorebay/ui/button";
import { FileTile } from "@lorebay/ui/file-tile";
import { PageHeader } from "@lorebay/ui/page-header";
import { FileText } from "lucide-react";
import {
  FileView,
  type FileViewProps,
} from "../views/spaces/files/file-view/file-view";
import type {
  FileAction,
  FileAddress,
  FileCopy,
  FileDeletePreviewState,
  FileViewRecord,
} from "../views/spaces/files/file-view/file-record";
import { useFileSession, type FileSession } from "./space-file-session";
import { SampleAppFrame } from "./frame-search";
import { world } from "@lorebay/ui/story-data";
import { useContext, useLayoutEffect, useState } from "react";
import { adjustTaskWaiting, sharedFrame, spaceReaderFrame } from "./frame";
import { crewAddress, fileFixtures, linkRecord } from "./space-files";
import { resolveFileSelection, sampleFileComparison } from "./file-address";
import {
  crewRequestDelta,
  goalWithCrewPayment,
  recordCrewPayment,
} from "./crew-request-session";
import { GoalStory } from "./goal-story";
import {
  GoalTermsOwner,
  goalWithFileTombstones,
  type useLinkedGoalFindings,
} from "./goal-findings";
import { sampleBases } from "./ways-in";
import { addressedGoal } from "./space-goals";
import { resultHistory } from "./task-history";
import { AddressedTaskStory, type TaskReviewSession } from "./task-story";
import type { Task } from "../views/spaces/tasks/tasks-list/tasks-list-model";
import {
  addressedTask,
  listTaskFixtures,
  mayGiveTaskVerdict,
  reviewPermissions,
  taskReviewWasWithdrawn,
  taskWithRecordedVerdict,
  webTaskVerdict,
  withTaskResult,
  withTaskVerdict,
  type TaskAuthority,
  type TaskResultHistory,
} from "./space-tasks";

function comparisonFiles(state: string): FileViewRecord[] {
  const files = fileFixtures(state);
  const first = requiredFixture(files[0], "file view");
  if (state === "one-version")
    return [{ ...first, versions: first.versions.slice(0, 1) }];
  if (state === "long-name") {
    return [
      {
        ...first,
        title: [
          first.title,
          ...world.tasks.slice(0, 5).map((task) => task.title),
        ].join(" · "),
      },
      ...files.slice(1),
    ];
  }
  if (state === "deleted-version-gone") {
    return [
      {
        ...first,
        versions: first.versions.map((copy) =>
          copy.number === 2
            ? {
                ...copy,
                source: undefined,
                picture: undefined,
                deleted: {
                  by: sharedFrame.viewer.name,
                  date: "Nov 25",
                  reason: "Wrong prices",
                },
              }
            : copy,
        ),
      },
      ...files.slice(1),
    ];
  }
  if (state === "restored-list" || state === "restore-deleted-latest") {
    const earlier = requiredFixture(
      first.versions.find(({ number }) => number === 1),
      first.title,
    );
    return [
      {
        ...first,
        versions: [
          {
            ...earlier,
            number: 3,
            author: { name: sharedFrame.viewer.name },
            restoredFrom: 1,
            result: undefined,
            verdict: undefined,
            verified: undefined,
            checkIds: undefined,
            deleted:
              state === "restore-deleted-latest"
                ? {
                    by: sharedFrame.viewer.name,
                    date: "Nov 25",
                    reason: "Removed an outdated handout",
                  }
                : undefined,
          },
          ...first.versions,
        ],
      },
      ...files.slice(1),
    ];
  }
  if (
    ![
      "compare",
      "compare-csv",
      "compare-large",
      "compare-deleted",
      "compare-hidden",
    ].includes(state)
  )
    return files;
  const csv = state === "compare-csv";
  const file = csv
    ? requiredFixture(
        files.find(({ kindCode }) => kindCode === "csv"),
        "CSV file",
      )
    : first;
  const versions = file.versions.length >= 2 ? file.versions : first.versions;
  const hidden = state === "compare-hidden";
  const difference = csv
    ? "  request,channel\r\n- Troubleshooting,phone\r\n+ Troubleshooting,email\r\n"
    : `  # Support for your crew\n- Reach us by **phone and email**.\n+ Reach us by **email**.\n+ \n+ Requests from the help center${hidden ? "\u200B" : ""} reach the same queue.\n`;
  const unavailable =
    state === "compare-large"
      ? "too_large"
      : state === "compare-deleted"
        ? "deleted"
        : undefined;
  const sample: FileViewRecord = {
    ...file,
    document: undefined,
    versions: versions.map((version) =>
      unavailable === "deleted" && version.number === 1
        ? {
            ...version,
            deleted: {
              by: sharedFrame.viewer.name,
              date: version.date,
              reason: "Removed a draft with an outdated support number",
            },
          }
        : version,
    ),
    comparison: {
      difference: unavailable ? null : difference,
      unavailable,
      largest: unavailable === "too_large" ? "256 KB" : undefined,
      sides: [1, 2].map((number) => ({
        number,
        hiddenRuns: hidden && number === 2 ? 1 : undefined,
        download:
          unavailable === "too_large"
            ? `data:text/markdown,${encodeURIComponent(versions.find((copy) => copy.number === number)?.source ?? "")}`
            : undefined,
      })),
    },
  };
  return [sample, ...files.filter(({ id }) => id !== sample.id)];
}

function blobDownload(name: string, blob: Blob) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = name;
  link.click();
  setTimeout(() => {
    URL.revokeObjectURL(url);
  }, 1000);
}
function download(file: FileViewRecord, copy: FileCopy) {
  if (!copy.picture) {
    blobDownload(
      file.filename,
      new Blob([copy.source ?? ""], {
        type:
          file.kind === "Markdown"
            ? "text/markdown"
            : "application/octet-stream",
      }),
    );
    return;
  }
  const canvas = document.createElement("canvas");
  canvas.width = 1200;
  canvas.height = 675;
  const context = canvas.getContext("2d");
  if (!context) return;
  context.fillStyle = "#12353b";
  context.fillRect(0, 0, 1200, 675);
  context.fillStyle = "#e4edef";
  context.font = "600 70px Georgia";
  context.fillText(copy.picture.letter ?? copy.picture.name, 70, 180);
  context.font = "600 46px Georgia";
  context.fillText(copy.picture.title, 70, 370);
  context.font = "32px Arial";
  context.fillText(copy.picture.detail, 70, 500);
  canvas.toBlob((blob) => {
    if (blob) blobDownload(file.filename, blob);
  });
}

function availabilityFor(state: string): FileViewProps["state"] {
  if (state === "not-found") return "unknown";
  if (state === "no-access" || state === "offline" || state === "loading")
    return state;
  return "ready";
}

function resolveFileAddress(
  files: readonly FileViewRecord[],
  href: string,
): FileAddress {
  const target = new URL(href, "https://lorebay.example.com");
  const file = files.find(({ href }) => href === target.pathname);
  const selection =
    file && resolveFileSelection(target.searchParams, file.versions);
  return file && selection ? { record: file.id, ...selection } : { record: "" };
}

function fileWithResult(
  file: FileViewRecord,
  history: TaskResultHistory,
  records?: readonly Task[],
): FileViewRecord {
  const taskHref = file.task?.href;
  if (!taskHref) return file;
  const changes = history[taskHref];
  const current = records?.find(({ href }) => href === taskHref);
  return {
    ...file,
    versions: file.versions.map((copy) => {
      if (copy.result === undefined) return copy;
      const update = changes?.[copy.result];
      const recorded = update?.decision?.verdict;
      const verdict =
        recorded === "changes"
          ? "returned"
          : (recorded ??
            (current?.version === copy.result ? current.status : undefined));
      return {
        ...copy,
        verdict:
          (verdict === "delivered" && taskReviewWasWithdrawn(current)) ||
          verdict === "accepted" ||
          verdict === "declined" ||
          verdict === "returned"
            ? verdict
            : copy.verdict,
        verified: update?.tested ?? copy.verified,
      };
    }),
  };
}

function fileAtAddress(
  file: FileViewRecord,
  address: FileAddress,
  history: TaskResultHistory,
): FileViewRecord {
  if (file.id !== address.record) return file;
  const number = address.compare?.[1] ?? address.version;
  const copy =
    number === undefined
      ? file.versions[0]
      : file.versions.find((version) => version.number === number);
  const task = file.task;
  if (
    !copy ||
    !task ||
    copy.result === undefined ||
    copy.restoredFrom !== undefined
  )
    return { ...file, earlierNote: undefined, live: undefined };

  const decision = history[task.href]?.[copy.result]?.decision;
  const earlierNote =
    decision?.verdict === "changes"
      ? [
          decision.actor
            ? `${decision.actor} returned v${String(copy.result)}`
            : `Returned v${String(copy.result)}`,
          decision.reason,
        ]
          .filter(Boolean)
          .join(" · ")
      : copy.result === 1
        ? file.earlierNote
        : undefined;
  const chapter =
    file.live &&
    !copy.deleted &&
    resultHistory.find(
      ({ version, path }) =>
        version === copy.result && path.startsWith(`${task.href}/live?`),
    );
  const source = chapter && chapter.records.find(({ id }) => id === file.id);
  const live =
    chapter &&
    (file.live?.href === chapter.path
      ? file.live
      : source && {
          title: `${task.title} · Chapter ${String(chapter.number)}`,
          href: chapter.path,
          question: `${chapter.headline} · ${source.words}`,
        });
  return { ...file, earlierNote, live: live || undefined };
}

export function SampleFileRows({
  records,
  onOpen,
}: {
  records: readonly FileViewRecord[];
  onOpen: (file: FileViewRecord) => void;
}) {
  const files = records.filter(({ removed }) => !removed);
  if (!files.length) return <p>No files yet.</p>;
  return files.map((file) => {
    const version = file.versions.find(({ deleted }) => !deleted);
    return (
      <FileTile
        key={file.href}
        variant="row"
        name={file.filename}
        preview={{
          kind: "kind",
          icon: FileText,
          extension: file.kind,
          size: version?.size ?? "",
        }}
        href={file.href}
        version={version && `Version ${String(version.number)}`}
        onClick={(event) => {
          if (!isPlainLinkClick(event)) return;
          event.preventDefault();
          onOpen(file);
        }}
      />
    );
  });
}

function FileRecordStory({
  state,

  phone = false,
  recordHref,
  records,
  recordLink,
  linkId = "crew-plan-sheet",
  attachmentFile,
  fileSession,
  goalSession,
  memberSession,
  taskReview,
  context,
  origin,
  commentStory,
  routed,
  panel,
  plainPreview,
  plainPreviewActions,
  onBack,
}: {
  state: string;

  phone?: boolean;
  recordHref?: string;
  records?: FileViewRecord[];
  recordLink?: LinkCardRecord;
  linkId?: string;
  attachmentFile?: File;
  fileSession?: FileSession;
  goalSession?: ReturnType<typeof useLinkedGoalFindings>;
  memberSession?: MemberSession;
  taskReview?: TaskReviewSession;
  context?: {
    authority: TaskAuthority;
    entryAttachment?: boolean;
    knowledgeAttachmentHref?: string;
    offline?: boolean;
    readOnly?: boolean;
    onRetry: () => void;
  };
  origin?: FileViewProps["origin"];
  routed?: {
    space: { id: string; name: string; href: string };
    access: SpaceAccess;
    tasks: readonly Task[];
    inlineCollection?: boolean;
    navigate: (href: string) => void;
  };
  /** Draws the file alone, for a side panel whose page the caller owns. */
  panel?: { navigate: (href: string) => void };
  plainPreview?: FileViewProps["plainPreview"];
  plainPreviewActions?: FileViewProps["plainPreviewActions"];
  onBack?: () => void;
  commentStory?: {
    comments: FileViewProps["fileComments"];
    viewer: (typeof world.people)[number];
    onVersionChange: (version: number) => void;
  };
}) {
  const webBase = useContext(FrameWebBase);
  const scope = useContext(SampleRouteScope);
  const spaceId = routed?.space.id ?? "crew";
  const spaceName = routed?.space.name ?? "Crew launch";
  const spaceHref = routed?.space.href ?? crewAddress;
  const allFilesHref = spaceHref + "/files";
  const [fixtures] = useState(() => records ?? comparisonFiles(state));
  const ownSession = useFileSession();
  const pins = useStoryPins();
  const routedPinReader = useSpaceStoryReader();
  const linkJourney = state.startsWith("link-") && !routedPinReader;
  const linkSession = useSpaceStorySession();
  const [linkDestination, setLinkDestination] = useSpaceStoryNavigation();
  const session =
    fileSession ?? (linkJourney ? linkSession.fileSession : ownSession);
  const fileRecords = session.records;
  const sourceFiles = fixtures.map((file) => fileRecords[file.href] ?? file);
  const [address, setAddress] = useState<FileAddress>(() => {
    const first = requiredFixture(sourceFiles[0], "file view");
    const suffix =
      state === "older-version"
        ? "?v=1"
        : state === "restore-deleted-latest" || state === "deleted-version-gone"
          ? "?v=2"
          : state.startsWith("compare")
            ? "?compare=1..2"
            : "";
    return resolveFileAddress(sourceFiles, recordHref ?? first.href + suffix);
  });
  const [availability, setAvailability] = useState(() =>
    availabilityFor(state),
  );
  const [localResults, setLocalResults] = useState<TaskResultHistory>({});
  const status = context?.offline ? "offline" : availability;
  const [backAtSpaces, setBackAtSpaces] = useState(false);
  const [notice, setNotice] = useState<string>();
  const linkHref = storyLinkHref(crewAddress, linkId);
  const [initialLink] = useState(
    () =>
      recordLink ??
      (state.startsWith("link-")
        ? linkRecord(state === "link-reported")
        : undefined),
  );
  const link = session.links[linkHref] ?? initialLink;
  const [location, setLocation] = useState<string>();
  const [shortcuts, setShortcuts] = useState(true);
  const base = sharedFrame;
  const unavailable =
    status === "unknown" ||
    status === "no-access" ||
    !address.record ||
    commentStory?.comments?.record.unavailableLink;
  const readOnly =
    context?.readOnly ??
    (state === "read-only" ||
      state === "delete-version-held" ||
      state === "delete-version-archived-owner" ||
      state === "delete-version-archived-admin");
  const archived =
    state === "delete-version-archived-owner" ||
    state === "delete-version-archived-admin";
  const originAuthority: TaskAuthority = context?.authority ?? {
    name:
      state === "delete-version-archived-admin"
        ? (world.people[1]?.name ?? world.me.name)
        : state === "delete-version-contributor"
          ? (world.people[2]?.name ?? world.me.name)
          : world.me.name,
    role:
      state === "delete-version-archived-admin"
        ? "Admin"
        : state === "delete-version-contributor"
          ? "Contributor"
          : "Owner",
    writable: !readOnly,
  };
  const viewer = commentStory?.viewer.name ?? originAuthority.name;
  const person =
    commentStory?.viewer ??
    [world.me, ...world.people].find(({ name }) => name === viewer);
  const frameViewer = person ?? base.viewer;
  const ownMemberSession = useMemberSession();
  const members = memberSession ?? ownMemberSession;
  const goals = goalSession ?? members.findings;
  const results = taskReview?.results ?? {
    ...localResults,
    ...members.state?.results,
  };
  const access =
    routed?.access ??
    currentSpaceAccess(
      {
        id: person && "id" in person ? person.id : "elena",
        role: originAuthority.role,
        availability:
          status === "offline" || status === "offline-empty"
            ? "offline"
            : readOnly
              ? "read-only"
              : "ready",
      },
      members,
    );
  const authority = { ...originAuthority, role: access.role };
  const canContribute = authority.role !== "Viewer";
  const lead = authority.role === "Owner" || authority.role === "Admin";
  const canAlterVersions =
    !context?.entryAttachment && (archived ? authority.role === "Owner" : lead);
  const canReport = !readOnly && status === "ready";
  const canWrite =
    authority.writable && canContribute && !readOnly && status === "ready";
  const pinReader = storyPinReader(
    routedPinReader?.access.id ?? access.id,
    viewer,
  );
  const [dialog, setDialog] = useState<FileViewProps["dialog"]>(() => {
    const file = sourceFiles.find(({ id }) => id === address.record);
    const action =
      state === "delete-version" ||
      state === "delete-version-empty" ||
      state === "delete-version-full" ||
      state === "delete-version-held" ||
      state === "delete-version-archived-owner"
        ? ({ kind: "delete", version: 2 } as const)
        : state === "remove-attachment"
          ? ({ kind: "remove" } as const)
          : undefined;
    if (!action || !file) return;
    const version =
      "version" in action
        ? action.version
        : (address.version ?? file.versions[0]?.number);
    if (version === undefined) return;
    return {
      offerId: `${state}:${file.id}:${String(version)}`,
      action,
      selectedVersion: version,
      subject: {
        namespace: world.org.slug,
        namespaceId: world.org.id,
        viewerId: pinReader.id,
        spaceId,
        recordId: file.id,
        version,
      },
    };
  });
  const pinSpace = routed?.space.id ?? routedPinReader?.spaceId ?? "crew";
  const pinAccess = {
    readable: !unavailable,
    writable: canWrite && (routedPinReader?.writable ?? true),
    lead,
  };
  usePinAccess(pins, pinSpace, pinReader, pinAccess);
  const fallbackFile = sourceFiles.find(({ id }) => id === address.record);
  const fallbackCopy =
    address.version === undefined
      ? fallbackFile?.versions[0]
      : fallbackFile?.versions.find(({ number }) => number === address.version);
  const pinFallback =
    state === "read-only"
      ? link
        ? colleaguePin(linkPin(link, linkId, crewAddress, pinSpace))
        : fallbackFile && fallbackCopy
          ? colleaguePin(physicalFilePin(fallbackFile, fallbackCopy, pinSpace))
          : undefined
      : undefined;
  const storedPins = pins.pins({ kind: "space", space: pinSpace }, pinFallback);
  useLayoutEffect(() => {
    if (context?.knowledgeAttachmentHref && routedPinReader) return;
    for (const file of sourceFiles) {
      const row = {
        space: pinSpace,
        kind: "file",
        id: file.id,
        title: file.title,
      } as const;
      pins.checkRecord(row, (saved) =>
        file.removed ||
        !file.versions.some(
          ({ number, deleted }) => number === saved.version && !deleted,
        )
          ? "You can no longer open this copy."
          : undefined,
      );
    }
  });
  const taskSources =
    routed?.tasks ??
    taskReview?.records ??
    listTaskFixtures("default", authority);
  function effectiveTask(source: Task) {
    const task = taskWithRecordedVerdict(source, results, authority);
    return task.href?.startsWith(crewAddress + "/tasks/")
      ? taskAfterMemberChange(
          taskAfterAnswers(task, members.state),
          members.state,
        )
      : task;
  }
  const taskRecords = taskSources.map((task) =>
    goals.taskWithGoalTitle(effectiveTask(task), goalAtHref),
  );
  const crewRequests = members.state?.crewRequests;
  function localGoalKey(href: string) {
    const route = matchRoute(new URL(href, sampleBases.web).pathname);
    return route?.id === "goal" &&
      route.params.namespace === world.org.slug &&
      route.params.space === spaceId
      ? route.params.key
      : undefined;
  }
  function localGoalRecords() {
    return (
      goals.collection(spaceId)?.goals ??
      (spaceId === "crew" ? members.state?.goalRecords : undefined)
    );
  }
  function storedGoalAtHref(href: string) {
    const key = localGoalKey(href);
    return key
      ? localGoalRecords()?.find((goal) => goal.key === key)
      : undefined;
  }
  function goalAtHref(href: string) {
    const key = localGoalKey(href);
    if (!key) return undefined;
    return (
      localGoalRecords()?.find((goal) => goal.key === key) ??
      addressedGoal(href, canWrite, viewer, undefined, access.id)
    );
  }
  const files = sourceFiles.map((file): FileViewRecord => {
    const versioned = fileWithResult(file, results, taskRecords);
    const loaded = fileAtAddress(
      file.id === address.record
        ? sampleFileComparison(versioned, address.compare)
        : versioned,
      address,
      results,
    );
    const pin = storedPins.find(
      ({ kind, id }) => kind === "file" && id === file.id,
    );
    const view = {
      ...loaded,
      pins:
        pin?.version !== undefined
          ? [{ version: pin.version, by: pin.by, place: "Overview and Files" }]
          : [],
    };
    if (!view.goal) return view;
    const boundId = view.goal.id;
    const storedById = boundId
      ? localGoalRecords()?.find((goal) => goal.id === boundId)
      : undefined;
    if (boundId && !storedById) return view;
    const stored = storedById ?? storedGoalAtHref(view.goal.href);
    const base = stored ?? goalAtHref(view.goal.href);
    const saved = goals.read(base);
    if (!saved || (saved === base && !stored)) return view;
    return {
      ...view,
      goal: {
        ...view.goal,
        id: saved.id,
        href: saved.href,
        title: saved.title,
      },
      checks: view.checks?.map(
        (check) =>
          saved.checks.find(({ id }) => id === check.id) ?? {
            id: check.id,
            title: check.title,
            state: "unchecked",
            summary: "Not checked",
            finding: "This check is no longer part of the goal.",
            proof: { href: saved.href, label: "Open goal" },
          },
      ),
    };
  });

  function recordVerdict(
    ...[key, verdict, version, note, details]: Parameters<
      TaskReviewSession["onVerdict"]
    >
  ) {
    const current = taskRecords.find((task) => task.key === key);
    if (
      !canWrite ||
      !current?.href ||
      !mayGiveTaskVerdict(current, authority, verdict, version, note)
    )
      return false;
    if (taskReview)
      return taskReview.onVerdict(key, verdict, version, note, details);
    const href = current.href;
    const recorded = webTaskVerdict(
      verdict,
      viewer,
      current.sponsor,
      note,
      details,
    );
    saveResults(href, (prior) => withTaskVerdict(prior, current, recorded));
    return true;
  }
  function recordTested(
    ...[href, version, tested]: Parameters<TaskReviewSession["onTested"]>
  ) {
    if (!canWrite) return;
    if (taskReview) taskReview.onTested(href, version, tested);
    else
      saveResults(href, (prior) =>
        withTaskResult(prior, href, version, { tested }),
      );
  }
  function saveResults(
    href: string,
    change: (current: TaskResultHistory) => TaskResultHistory,
  ) {
    if (href.startsWith(crewAddress + "/tasks/"))
      changeMemberResults(members, access, change);
    else setLocalResults(change);
  }
  const routedFrame = useRoutedSpaceFrame();
  const fileFrame =
    routedFrame ??
    adjustTaskWaiting(
      viewer === world.me.name
        ? {
            spaces: base.spaces.map((entry) =>
              entry.id === "crew" ? { ...entry, lead } : entry,
            ),
            counts: base.counts,
          }
        : spaceReaderFrame(base, {
            space: "crew",
            lead,
            waiting: taskSources.filter(({ waiter }) => waiter === viewer)
              .length,
          }),
      "crew",
      taskWaitingDelta(taskSources, taskRecords, viewer) +
        crewRequestDelta(access.id, crewRequests),
    );
  const fileRouteScope = intersectSampleRouteScope(scope, routedFrame);
  const fileNavigation = sampleNavigation(
    {
      ...base,
      ...fileFrame,
      ...fileRouteScope,
      ...(state === "previews-off" && {
        released: new Set(
          [...base.released].filter((surface) => surface !== "previews"),
        ),
      }),
    },
    navigatePublished,
    canWrite,
  );
  const spaceMenu = useSpaceMenu({
    phone,
    spaceId,
    spaceName,

    access,
    session: members,
    taskReview: {
      records: taskSources,
      results,
      onVerdict: recordVerdict,
      onTested: recordTested,
    },
    visible: !unavailable && status !== "loading",
    navigate: (href) => {
      navigate(href);
    },
  });
  const record = files.find(({ id }) => id === address.record);
  function findTask(href: string) {
    const source = addressedTask(href, authority, taskSources)?.task;
    return source && effectiveTask(source);
  }
  function canRestore(file?: FileViewRecord) {
    const task = file?.task && findTask(file.task.href);
    return (
      canAlterVersions &&
      !!task &&
      ["review", "returned", "done"].includes(task.group)
    );
  }
  const currentTask = record?.task && findTask(record.task.href);
  const mayReview =
    canWrite &&
    !!currentTask &&
    currentTask.status !== "accepted" &&
    reviewPermissions(currentTask, authority).mayReview;
  const allFiles = location === allFilesHref;

  function updateFile(
    file: FileViewRecord,
    update: (current: FileViewRecord) => Partial<FileViewRecord> | undefined,
  ) {
    const source = sourceFiles.find(({ href }) => href === file.href);
    return source ? session.changeFile(source, update) : false;
  }
  function canRemove(file?: FileViewRecord) {
    return Boolean(
      file?.attached &&
      !context?.entryAttachment &&
      (lead ||
        (canContribute &&
          file.versions.some(
            ({ number, author }) => number === 1 && author.name === viewer,
          ))),
    );
  }

  function act(
    file: FileViewRecord,
    action: FileAction,
    words: string,
    subject: FileActionSubject,
  ): FileActionResult {
    const refusal = { kind: "refused" } as const;
    if (
      subject.namespaceId !== world.org.id ||
      subject.viewerId !== pinReader.id ||
      subject.spaceId !== spaceId ||
      subject.recordId !== file.id ||
      ("version" in action && subject.version !== action.version) ||
      (!canWrite && action.kind !== "delete") ||
      file.removed ||
      (action.kind === "delete" && (!canAlterVersions || !words.trim())) ||
      (action.kind === "restore" && !canRestore(file)) ||
      (action.kind === "remove" && !canRemove(file)) ||
      ((action.kind === "correct" || action.kind === "comments") &&
        !words.trim())
    )
      return refusal;
    const change = (
      patch: (
        current: FileViewRecord,
        basis: FileCopy,
      ) => Partial<FileViewRecord> | undefined,
    ) =>
      updateFile(file, (current) => {
        const basis = current.versions.find(
          ({ number }) => number === subject.version,
        );
        return !current.removed && basis && !basis.deleted
          ? patch(current, basis)
          : undefined;
      });
    switch (action.kind) {
      case "delete":
        if (
          !change((current, basis) => ({
            versions: current.versions.map((copy) =>
              copy === basis
                ? {
                    ...copy,
                    source: undefined,
                    picture: undefined,
                    deleted: { by: viewer, date: "Nov 25", reason: words },
                  }
                : copy,
            ),
          }))
        )
          return refusal;
        pins.forget({
          space: pinSpace,
          kind: "file",
          id: file.id,
          title: file.title,
          version: action.version,
        });
        setAddress({ record: file.id, version: action.version });
        setNotice(`Version ${String(action.version)} deleted`);
        break;
      case "restore": {
        if (state === "restore-refused")
          return {
            kind: "refused",
            message: "There isn’t enough storage to restore this file.",
            limit: { figure: "2 GB", setBy: world.org.name },
          };
        const rawFile = sourceFiles.find(({ href }) => href === file.href);
        if (!rawFile) return refusal;
        const number =
          Math.max(...rawFile.versions.map(({ number }) => number)) + 1;
        if (
          !change((current, basis) =>
            current.versions.some((copy) => copy.number >= number)
              ? undefined
              : {
                  versions: [
                    {
                      ...basis,
                      number,
                      author: { name: viewer },
                      restoredFrom: basis.number,
                      verdict: undefined,
                      result: undefined,
                      verified: undefined,
                      checkIds: undefined,
                      date: "Nov 25",
                    },
                    ...current.versions,
                  ],
                },
          )
        )
          return refusal;
        setAddress({ record: file.id, version: number });
        setNotice(`Restored v${String(action.version)} as v${String(number)}`);
        break;
      }
      case "remove":
        if (
          !change((current) =>
            canRemove(current) ? { removed: true } : undefined,
          )
        )
          return refusal;
        pins.forget({
          space: pinSpace,
          kind: "file",
          id: file.id,
          title: file.title,
        });
        setNotice("Attachment removed");
        break;
      case "correct":
        if (
          !change(() => ({ correctedDescription: { text: words, by: viewer } }))
        )
          return refusal;
        setNotice("Description corrected");
        break;
      case "comments":
        return change((current) => {
          const roots = current.comments ?? [];
          const reply = action.replyToId;
          if (
            reply &&
            !roots.some(
              ({ id, deleted, removedText }) =>
                id === reply && !deleted && !removedText,
            )
          )
            return undefined;
          const all = roots.flatMap((root) => [root, ...(root.replies ?? [])]);
          const latest = all.reduce((max, { id }) => {
            const match = /^comment-(\d+)$/u.exec(id);
            return match ? Math.max(max, Number(match[1])) : max;
          }, 0);
          const added = {
            id: `comment-${String(latest + 1)}`,
            author: { id: viewer, name: viewer },
            age: "just now",
            dateTime: "2026-11-25T12:00:00Z",
            text: words,
            mentions: action.mentions,
          };
          return {
            comments: reply
              ? roots.map((root) =>
                  root.id === reply
                    ? { ...root, replies: [...(root.replies ?? []), added] }
                    : root,
                )
              : [...roots, added],
          };
        })
          ? undefined
          : refusal;
      case "chapter":
        return refusal;
    }
    setDialog(undefined);
  }

  function navigatePublished(href: string) {
    const target = sampleRouteAddress(webBase, href, fileRouteScope);
    if (target) navigate(target.href);
  }

  function navigate(href: string) {
    const outer = routed ?? panel;
    if (outer) {
      outer.navigate(href);
      return;
    }
    if (
      linkJourney &&
      [crewAddress, crewAddress + "/overview", crewAddress + "/files"].includes(
        href,
      )
    ) {
      linkSession.setLayouts((current) =>
        current["crew:overview"]
          ? current
          : {
              ...current,
              "crew:overview": [widget("pinned", "L"), ...arranged],
            },
      );
      setLinkDestination(href);
      return;
    }
    if (href !== allFilesHref && href.includes("/files/")) {
      setAddress(resolveFileAddress(files, href));
      setNotice(undefined);
      setLocation(undefined);
    } else setLocation(href);
  }

  if (linkJourney && linkDestination)
    return (
      <SpaceStoryDestination
        href={linkDestination}
        phone={phone}

        session={linkSession}
        onBack={() => {
          setLinkDestination(undefined);
        }}
        navigate={setLinkDestination}
      />
    );

  if (backAtSpaces)
    return (
      <DirectoryStory
        state="default"

        phone={phone}
        access={access}
        memberSession={members}
      />
    );
  if (spaceMenu.route) return spaceMenu.route;
  if (location === crewAddress + "/tasks")
    return (
      <TasksListStory
        state="default"

        phone={phone}
        access={access}
        memberSession={members}
        onBack={() => {
          setLocation(undefined);
        }}
      />
    );
  if (location?.includes("/tasks/")) {
    const source = addressedTask(location, authority, taskSources)?.task;
    const active = source && effectiveTask(source);
    return (
      <AddressedTaskStory
        requestMembers={members.state}
        href={location}

        phone={phone}
        authority={{ ...authority, writable: canWrite }}
        records={taskRecords}
        readerFrame={{ ...fileFrame, viewer: frameViewer }}
        answer={
          source && active
            ? taskAnswerControls(members, source, active, access)
            : undefined
        }
        results={results}
        fileRecords={fileRecords}
        onVerdict={recordVerdict}
        onTested={recordTested}
        onNavigate={navigate}
        onBack={() => {
          setLocation(undefined);
        }}
      />
    );
  }
  if (location?.includes("/goals/")) {
    const addressed = goals.read(goalAtHref(location));
    const record =
      addressed &&
      (addressed.href.startsWith(crewAddress + "/goals/")
        ? goalWithCrewPayment(
            goalAfterMemberChange(addressed, members.state, viewer, access.id),
            access,
            crewRequests,
          )
        : addressed);
    if (record)
      return (
        <GoalTermsOwner.Provider
          value={goals.owner(
            record,
            viewer,
            canWrite,
            (id) => {
              if (record.href.startsWith(crewAddress + "/goals/"))
                offerGoalOwnership(members, access, record, id);
            },
            (before, after) => {
              recordGoalMembershipEffects(
                members,
                access,
                before,
                after,
                taskRecords,
              );
            },
            record.href.startsWith(crewAddress + "/goals/")
              ? goalOwnershipCandidates(members, access)
              : [],
            access.id,
          )}
        >
          <GoalStory
            recordAccess={access}
            requestMembers={members.state}
            state={record.key === "G-4" ? "target" : "default"}
            record={goalWithFileTombstones(
              { ...record, mayCheck: canWrite && record.mayCheck },
              fileRecords,
            )}
            paymentHistory={
              record.key === "G-1" ? crewRequests?.payment : undefined
            }
            paymentTransfer={
              record.key === "G-1" ? crewRequests?.transfers["R-33"] : undefined
            }
            onPaymentRecorded={(verb, reason) => {
              if (
                canWrite &&
                record.request?.id === "R-33" &&
                record.request.mayDecide
              )
                recordCrewPayment(members, access, verb, reason);
            }}
            recordViewer={
              person ? { ...person } : { ...base.viewer, name: viewer }
            }
            recordFrame={fileFrame}
            ownership={
              record.href.startsWith(crewAddress + "/goals/")
                ? goalOwnershipOffer(members, access, record)
                : undefined
            }
            onCheckRecorded={(check) => {
              goals.save(record, check, access.id);
            }}
            onRecordLink={(href) => {
              if (!href.includes("/files/")) return false;
              navigate(href);
              return true;
            }}
            initialCheck={
              new URL(location, "https://lorebay.example.com").searchParams.get(
                "check",
              ) ?? undefined
            }
            onExit={() => {
              setLocation(undefined);
            }}
            phone={phone}
          />
        </GoalTermsOwner.Provider>
      );
  }

  const deleteVersion =
    dialog?.action.kind === "delete" ? dialog.action.version : undefined;
  const storyDeletePreview: FileDeletePreviewState | undefined =
    deleteVersion !== undefined
      ? {
          status: "ready",
          confirmation: "sample-confirmation",
          preview: {
            number: deleteVersion,
            size: 148_000,
            createdAt: "2026-11-18T14:00:00Z",
            checks:
              state === "delete-version-empty"
                ? []
                : (record?.checks ?? []).slice(0, 1).map((check, idx) => ({
                    id: check.id,
                    goal: `G-${String(idx + 1)}`,
                    check: `C-${String(idx + 1)}`,
                    goalTitle: record?.goal?.title ?? world.goals[0]?.name,
                    checkWording: check.title,
                  })),
            results:
              state === "delete-version-empty" || !record?.task
                ? []
                : [
                    {
                      taskId: record.task.key,
                      task: record.task.key,
                      taskTitle: record.task.title,
                      version: 1,
                    },
                  ],
            pins:
              state === "delete-version-empty"
                ? []
                : state === "delete-version-full"
                  ? [
                      {
                        id: "pin-1",
                        place: 1,
                        byName: world.me.name,
                      },
                    ]
                  : (record?.pins ?? [])
                      .filter((pin) => pin.version === deleteVersion)
                      .map((pin, idx) => ({
                        id: `pin-${String(idx + 1)}`,
                        place: idx + 1,
                        byName: pin.by,
                      })),
          },
        }
      : undefined;
  const view = (
    <FileView
      navigation={fileNavigation}
      namespace={world.org.slug}
      spaceId={spaceId}
      spaceSlug={matchRoute(spaceHref)?.params.space ?? spaceId}
      spaceName={spaceName}
      deletePreview={storyDeletePreview}
      fileComments={commentStory?.comments}

      phone={phone}
      panel={Boolean(panel)}
      plainPreview={plainPreview}
      plainPreviewActions={plainPreviewActions}
      headingLevel={panel ? 2 : 1}
      hideBack={Boolean(panel)}
      state={status}
      address={address}
      files={files}
      dialog={dialog}
      permissions={{
        review: mayReview,
        correct: canContribute,
        comment: true,
        postComment: canContribute,
        remove: canRemove(record),
        restore: canRestore(record),
        delete: canAlterVersions,
      }}
      link={link}
      mayReportLink={canReport}
      namespaceId={world.org.id}
      viewer={viewer}
      viewerId={pinReader.id}
      allFilesHref={allFilesHref}
      tasksHref={spaceHref + "/tasks"}
      origin={origin}
      hiddenInitially={state === "hidden"}
      blockedReason={readOnly ? "This space is read-only." : undefined}
      receipt={notice}
      onNavigate={navigatePublished}
      onAddress={(next) => {
        if (next.record === commentStory?.comments?.fileId) {
          const number =
            next.version ??
            files
              .find(({ id }) => id === next.record)
              ?.versions.find(({ deleted }) => !deleted)?.number;
          if (number !== undefined) commentStory.onVersionChange(number);
        }
        setAddress(next);
        setNotice(undefined);
      }}
      onDialog={setDialog}
      onRetry={
        context?.onRetry ??
        (() => {
          setAvailability("ready");
        })
      }
      onBack={
        onBack ??
        (() => {
          setBackAtSpaces(true);
        })
      }
      onDownload={
        routed &&
        !attachmentFile &&
        !record?.versions.some(({ source }) => source !== undefined)
          ? undefined
          : (record, copy) => {
              if (copy.deleted || record.removed) return;
              if (attachmentFile) blobDownload(record.filename, attachmentFile);
              else download(record, copy);
            }
      }
      copyHref={
        record?.href &&
        record.href +
          (address.compare
            ? `?compare=${String(address.compare[0])}..${String(address.compare[1])}`
            : address.version
              ? `?v=${String(address.version)}`
              : "")
      }
      onAction={act}
      pinFor={(target) =>
        recordPinControls({
          pins,
          record:
            target.kind === "file"
              ? {
                  ...physicalFilePin(target.file, target.copy, pinSpace),
                  knowledgeAttachmentHref: context?.knowledgeAttachmentHref,
                }
              : linkPin(target.link, linkId, crewAddress, pinSpace),
          reader: pinReader,
          access: pinAccess,
          fallback: pinFallback,
          saved: () => {
            if (target.kind === "file") {
              const source = sourceFiles.find(
                ({ href }) => href === target.file.href,
              );
              if (source && !fileRecords[source.href])
                session.registerFile(source);
            } else {
              session.updateLinks((links) =>
                links[linkHref] ? links : { ...links, [linkHref]: target.link },
              );
            }
          },
        })
      }
      onReportLink={(reported, subject): FileActionResult => {
        if (
          !canReport ||
          !link ||
          subject.namespace !== world.org.slug ||
          subject.namespaceId !== world.org.id ||
          subject.spaceId !== spaceId ||
          subject.recordId !== link.id ||
          subject.version !== link.version
        )
          return { kind: "refused" };
        const updated = session.updateLinks((links) => {
          const current = links[linkHref] ?? link;
          if (
            current.id !== subject.recordId ||
            current.version !== subject.version ||
            current.reporters.some(({ id }) => id === pinReader.id) === reported
          )
            return links;
          return {
            ...links,
            [linkHref]: {
              ...current,
              reporters: reported
                ? current.reporters.some(({ id }) => id === pinReader.id)
                  ? current.reporters
                  : [...current.reporters, { id: pinReader.id, name: viewer }]
                : current.reporters.filter(({ id }) => id !== pinReader.id),
              reportedOn: reported
                ? current.live
                  ? "Nov 23, Nov 24, today"
                  : "today"
                : current.live
                  ? "Nov 23, Nov 24"
                  : undefined,
            },
          };
        });
        return updated ? undefined : { kind: "refused" };
      }}
      onPreviewReady={(file) => {
        updateFile(file, () => ({ preview: undefined }));
      }}
    />
  );
  const page = (
    <SampleAppFrame
      retainHref={routed?.inlineCollection ? allFilesHref : undefined}
      origin={{ session: linkSession, phone, access: access }}
      {...base}
      {...fileFrame}
      area="spaces"
      viewer={routedFrame?.viewer ?? frameViewer}
      spaceId={unavailable ? undefined : spaceId}
      section="files"
      breadcrumb={
        unavailable
          ? undefined
          : {
              ancestors: [{ label: spaceName, href: spaceHref }],
              current: "Files",
            }
      }

      spacePageLayout
      scrollPhoneWorkspace
      hideDesktopHeader={!allFiles || unavailable}
      phonePage={allFiles || unavailable ? undefined : "full"}
      onNavigate={navigate}
      {...spaceMenu.frame(fileFrame.spaces, navigate)}
      onSignOut={
        routed
          ? () => {
              routed.navigate(routePath("sign_in"));
            }
          : () => {
              setLocation(undefined);
            }
      }
      singleKeyShortcuts={shortcuts}
      onSingleKeyShortcutsChange={setShortcuts}
      onSearchSelect={({ id }) => {
        const file = files.find(({ id: key }) => id === key);
        if (file) setAddress({ record: file.id });
      }}
    >
      {spaceMenu.overlay}
      {allFiles ? (
        <>
          <PageHeader
            title="Files"
            description={spaceName}
            actions={
              <Button
                size={phone ? "touch" : "lg"}
                onClick={() => {
                  setLocation(undefined);
                }}
              >
                Back to file
              </Button>
            }
          />
          <SampleFileRows
            records={state === "no-access" ? files.slice(1) : files}
            onOpen={(file) => {
              setAddress({ record: file.id });
              setNotice(undefined);
              setLocation(undefined);
            }}
          />
        </>
      ) : (
        view
      )}
    </SampleAppFrame>
  );
  return (
    <SpaceStoryLinks navigate={navigate}>{panel ? view : page}</SpaceStoryLinks>
  );
}

export const FileViewStory = withStoryPins(FileRecordStory);
