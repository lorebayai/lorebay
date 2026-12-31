import { sampleProposalNotMe } from "./proposal-decisions";
import { formats } from "@lorebay/ui/format";
import { person, world } from "@lorebay/ui/story-data";
import { sampleNavigation } from "./frame";
import { sampleCounts } from "./frame";
import { useStoryRevision } from "./story-revision";
import { matchRoute, routePath } from "../routes";
import { FrameWebBase } from "../shell/app-frame";
import { Button } from "@lorebay/ui/button";
import {
  Dialog,
  DialogBackdrop,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@lorebay/ui/dialog";
import {
  useContext,
  useEffect,
  useEffectEvent,
  useMemo,
  useRef,
  useState,
  type MouseEvent,
  type ReactNode,
} from "react";
import { HealthStoryView } from "./health-story";
import { KnowledgeView } from "../views/spaces/knowledge/library/knowledge-view";
import {
  entriesIn,
  entryAddress,
  levelsAt,
  knowledgeFolderOptions,
  knowledgeHref,
  syntheticRulesFolderId,
  totalReads,
  type Entry,
  type Folder,
  type Location,
  type Waiting,
} from "../views/spaces/knowledge/library/model";
import { ReviewView } from "../views/spaces/knowledge/review/review-view";
import {
  decisionFor,
  proposalDecisions,
  type Decisions,
  type ReviewProposal,
} from "../views/spaces/knowledge/review/review-model";
import { knowledgeSearchCharacters } from "../api/knowledge-search";
import { commentExamples, useCommentsStory } from "./comments";
import { SampleAppFrame, useSampleCopy } from "./frame-search";
import { sharedFrame } from "./frame";
import { searchSample } from "./knowledge-search";
import { samplePersonalContext } from "./personal-context";
import { personalSettingsLinks } from "./settings";
import {
  useRoutedSpaceFrame,
  useSpaceStoryNavigation,
  useSpaceStorySession,
  useSpaceStoryReader,
} from "./space-story-route";
import {
  initialDecisions,
  knowledgeDate,
  knowledgeSample,
  projectLibrary,
  proposalCommentRecord,
  proposalCommentScenario,
  reviewFixture,
  reviewOptions,
  spaceKnowledgeLocation,
  sampleKnowledgeCopy,
  type LinkedKnowledgeLibrary,
} from "./knowledge";

type Destination = { title: string; detail?: string };
type Surface = "browse" | "review" | "health";

const healthOptions = { health: "Health", "health-empty": "Health · no flags" };
const libraryEdges = new Set([
  "busy",
  "error",
  "forbidden",
  "load-error",
  "offline",
  "readonly",
]);

function cutQuery(text: string) {
  return Array.from(text).slice(0, knowledgeSearchCharacters).join("");
}

function updateEntries(
  folder: Folder,
  cleared: ReadonlySet<string>,
  waiting: ReadonlySet<string>,
): Folder {
  return {
    ...folder,
    entries: folder.entries.map((entry) => ({
      ...entry,
      changeWaiting: !entry.removed && waiting.has(entry.id),
      ...(cleared.has(entry.id) && {
        flag: entry.flag === "review-due" ? undefined : entry.flag,
        reviewBy: undefined,
        markedUpToDateBy: {
          name: sharedFrame.viewer.name,
          initials: sharedFrame.viewer.initial,
          date: knowledgeDate,
        },
      }),
    })),
    folders: folder.folders.map((child) =>
      updateEntries(child, cleared, waiting),
    ),
  };
}

function ruleCharacters(entries: readonly Entry[]) {
  return entries.reduce(
    (total, entry) =>
      entry.rule && !entry.proposed && !entry.removed
        ? total + Array.from(entry.body).length
        : total,
    0,
  );
}

export interface KnowledgeStoryProps {
  state: string;
  phone?: boolean;

  linkedLibrary?: LinkedKnowledgeLibrary;
  limitLineEnd?: ReactNode;
  /** Which Personal context the landing page opens. */
  personalContext?: string;
}

export function KnowledgeStory(props: KnowledgeStoryProps) {
  const {
    state,
    phone = false,

    linkedLibrary,
    limitLineEnd,
    personalContext = state === "viewer"
      ? "viewer"
      : state === "readonly"
        ? "archived"
        : state === "offline"
          ? "offline"
          : "saved",
  } = props;
  return (
    <KnowledgeScenario
      key={`${state}:${personalContext}:${String(phone)}`}
      state={state}
      personalContext={personalContext}
      phone={phone}

      linkedLibrary={linkedLibrary}
      limitLineEnd={limitLineEnd}
    />
  );
}

function KnowledgeScenario({
  state,
  phone,
  personalContext: personalContextState,

  linkedLibrary,
  limitLineEnd,
}: Required<Omit<KnowledgeStoryProps, "linkedLibrary" | "limitLineEnd">> &
  Pick<KnowledgeStoryProps, "linkedLibrary" | "limitLineEnd">) {
  const webBase = useContext(FrameWebBase);
  const session = useSpaceStorySession();
  const routedReader = useSpaceStoryReader();
  const fixture = useMemo(() => knowledgeSample(state), [state]);
  const scopedMetadata =
    linkedLibrary?.space && linkedLibrary.space.id !== "crew";
  const review = useMemo(
    () => reviewFixture(scopedMetadata ? "review-empty" : state),
    [scopedMetadata, state],
  );
  const [libraryRoot] = useState(() => linkedLibrary?.root ?? fixture.root);
  const [location, setLocation] = useState<Location>(
    linkedLibrary?.location ?? fixture.initial,
  );
  const [query, setQuery] = useState(() => cutQuery(fixture.initialQuery));
  const [edge, setEdge] = useState(state);
  const [personalContext] = useState(() =>
    samplePersonalContext(personalContextState),
  );
  const [shortcuts, setShortcuts] = useState(true);
  const revised = useStoryRevision();
  const queue = useMemo(
    () =>
      revised
        ? review.queue.map((proposal) => ({
            ...proposal,
            changes: proposal.changes.map((change) => ({
              ...change,
              after: "Refunds start the week after the customer cancels.",
              revision: "revised",
              revisedAt: new Date().toISOString(),
            })),
          }))
        : review.queue,
    [revised, review],
  );
  const [cleared, setCleared] = useState<ReadonlySet<string>>(() => new Set());
  const [surface, setSurface] = useState<Surface>(
    Object.hasOwn(reviewOptions, state)
      ? "review"
      : Object.hasOwn(healthOptions, state)
        ? "health"
        : "browse",
  );
  const [target, setTarget] = useState(review.initial);
  const [decisions, setDecisions] = useState<Decisions>(() =>
    initialDecisions(state),
  );
  const [destination, setDestination] = useState<Destination>();
  const openChanges = useMemo(
    () =>
      state === "health-empty"
        ? []
        : [
            ...review.others,
            ...review.queue.flatMap((proposal) => {
              const standing = proposalDecisions(proposal, decisions);
              return proposal.changes
                .filter(
                  (change) =>
                    !change.stale &&
                    !standing[change.id] &&
                    proposal.condition !== "decided" &&
                    proposal.condition !== "viewer",
                )
                .map(({ entryId }) => ({ entryId, hours: proposal.hours }));
            }),
          ],
    [decisions, review, state],
  );
  const changesByEntry: Record<string, number> = {};
  for (const { entryId } of openChanges) {
    changesByEntry[entryId] = (changesByEntry[entryId] ?? 0) + 1;
  }

  const showTransientFolder = location.path[0] === "archives";
  const root = useMemo(() => {
    const projected = projectLibrary(libraryRoot, review.queue, decisions);
    const tree =
      state === "empty-folder" && !showTransientFolder
        ? {
            ...projected,
            folders: projected.folders.filter(({ id }) => id !== "archives"),
          }
        : projected;
    return updateEntries(
      tree,
      cleared,
      new Set(openChanges.map(({ entryId }) => entryId)),
    );
  }, [
    cleared,
    decisions,
    libraryRoot,
    openChanges,
    review.queue,
    showTransientFolder,
    state,
  ]);
  const all = entriesIn(root);
  const ruleLimit = {
    max: 10000,
    used:
      (scopedMetadata ? 0 : fixture.ruleUse * 100) +
      ruleCharacters(all) -
      (scopedMetadata ? 0 : ruleCharacters(entriesIn(fixture.root))),
  };
  const trail = location.trail ?? location.path;
  const levels = levelsAt(root, trail);
  const folder = levels.at(-1) ?? root;
  const entry = folder.entries.find(({ id }) => id === location.entryId);
  const folderEntries = new Set(entriesIn(folder).map(({ id }) => id));
  const leftIn = (group: ReviewProposal["group"]) =>
    review.queue.flatMap((proposal) => {
      const count =
        fixture.canReview && proposal.group === group
          ? proposal.changes.filter(
              (change) =>
                !change.stale &&
                !decisionFor(change, decisions) &&
                (!trail.length ||
                  (change.entryId && folderEntries.has(change.entryId)) ||
                  trail.every(
                    (segment, index) => segment === change.folderPath?.[index],
                  )),
            ).length
          : 0;
      return count ? [{ proposal, count }] : [];
    });
  const mine = leftIn("you");
  const shown = mine.length ? mine : leftIn("also");
  const [first] = shown;
  const count = shown.reduce((sum, row) => sum + row.count, 0);
  const waiting: Waiting | undefined =
    first &&
    (state === "empty-proposed" ||
      all.some(({ waitingChanges }) => waitingChanges))
      ? {
          actor: first.proposal.agent,
          harness: first.proposal.harness,
          group: mine.length ? "you" : "also",
          count,
          ...(count === 1 ? { entry: first.proposal.title } : {}),
          ...(mine.length ? {} : { waitsOn: "Dana Brooks" }),
          age: shown.reduce((a, b) =>
            a.proposal.hours >= b.proposal.hours ? a : b,
          ).proposal.age,
        }
      : undefined;
  const baseFrame = sharedFrame;
  const routedFrame = useRoutedSpaceFrame();
  const [, navigateStory] = useSpaceStoryNavigation();
  const commentScenario = proposalCommentScenario(state);
  const commentRecord = proposalCommentRecord(state);
  const proposalComments = useCommentsStory(
    "proposal",
    commentScenario ?? "populated",
    1,
    1,
    commentRecord?.primary,
  );
  const { record: beforeComments } = useCommentsStory(
    "proposal",
    "empty",
    1,
    1,
    commentRecord?.before,
  );
  const { record: afterComments } = useCommentsStory(
    "proposal",
    "empty",
    1,
    1,
    commentRecord?.after,
  );
  const { record: entryDiscussion } = useCommentsStory("entry", "closed", 2, 2);
  const reader = proposalComments.viewer;
  const readsOnly = !proposalComments.canWriteInSpace;
  const routed = { ...baseFrame, ...routedFrame };
  const frame = {
    ...routed,
    ...(commentScenario && {
      viewer: {
        name: reader.name,
        initial: reader.initial,
        email: reader.email,
      },
    }),
    ...(commentScenario &&
      readsOnly && {
        counts: sampleCounts(0),
        spaces: routed.spaces.map((item) => ({ ...item, waiting: 0 })),
      }),
  };
  const space =
    linkedLibrary?.space ??
    frame.spaces.find(({ id }) => id === "crew") ??
    baseFrame.spaces.find(({ id }) => id === "crew");
  if (!space) throw new Error("Crew launch is missing from the story cast.");
  const scopedNavigation = {
    navigation: sampleNavigation(frame, navigate, fixture.canEdit),
    namespace: world.org.slug,
    spaceId: space.id,
    spaceSlug: matchRoute(space.href)?.params.space ?? space.id,
  };
  const readerId =
    routedReader?.access.id ??
    person(frame.viewer.name)?.id ??
    world.me.personal;
  function publishLibrary() {
    if (linkedLibrary) linkedLibrary.onChange(root);
    else
      session.setKnowledge((previous) => ({
        ...previous,
        [`${readerId}:${scopedNavigation.spaceId}`]: root,
      }));
  }
  const publishRoot = useEffectEvent(publishLibrary);
  const before = useRef({ cleared, decisions });
  useEffect(() => {
    if (
      before.current.cleared === cleared &&
      before.current.decisions === decisions
    )
      return;
    before.current = { cleared, decisions };
    publishRoot();
  }, [cleared, decisions]);
  const home = routePath("knowledge", {
    namespace: scopedNavigation.namespace,
    space: scopedNavigation.spaceSlug,
  });
  const reviewSpace = { name: space.name, href: space.href };
  const addressUnavailable = edge === "error" || edge === "forbidden";
  function folderHref(
    path: readonly string[],
    order?: Location["order"],
    search = "",
  ) {
    const params = new URLSearchParams();
    if (path[0] === syntheticRulesFolderId) params.set("view", "rules");
    if (search) params.set("q", search);
    if (order && order !== "name") params.set("sort", order);
    const suffix = params.size ? `?${params.toString()}` : "";
    return (
      (path[0] === syntheticRulesFolderId
        ? home
        : knowledgeHref(home, levelsAt(root, path))) + suffix
    );
  }

  function entryHref(id: string) {
    const place = entryAddress(root, id);
    if (!place) return undefined;
    const levels = levelsAt(root, place.path);
    const entry = levels.at(-1)?.entries.find((item) => item.id === id);
    return entry ? knowledgeHref(home, levels, entry) : undefined;
  }

  function changeLocation(next: Location) {
    if (next.entryHref) {
      navigate(next.entryHref);
      return;
    }
    setLocation(next);
    setSurface("browse");
    setQuery("");
    if (addressUnavailable) setEdge("default");
  }

  function openEntry(id: string) {
    const place = entryAddress(root, id);
    if (place) changeLocation(place);
  }

  function openReview(current?: Entry) {
    const selected =
      current &&
      review.queue.find(({ changes }) =>
        changes.some(
          (change) =>
            change.entryId === current.id &&
            !change.stale &&
            !decisionFor(change, decisions),
        ),
      );
    setTarget(selected?.id ?? (phone ? undefined : first?.proposal.id));
    setSurface("review");
  }

  function mark(
    ids: readonly string[],
    subject: {
      namespace: string;
      spaceId: string;
      operation: "mark_up_to_date";
    },
  ): undefined | { kind: "refused"; message: string } {
    if (
      subject.namespace !== scopedNavigation.namespace ||
      subject.spaceId !== scopedNavigation.spaceId ||
      !fixture.canFix
    )
      return {
        kind: "refused",
        message: "This Knowledge entry is no longer available to update.",
      };
    setCleared((current) => new Set([...current, ...ids]));
  }

  function reviewContext(proposal: ReviewProposal) {
    return {
      navigation: scopedNavigation.navigation,
      space: reviewSpace,
      folderName:
        root.folders.find(({ id }) => id === proposal.folder)?.name ??
        "Knowledge",
      reviewer: {
        kind: "person" as const,
        name: frame.viewer.name,
        initials: frame.viewer.initial,
      },
      entries: all,
      baseHref: home,
      folders: knowledgeFolderOptions(root, formats("en").compare),
      preview: (_proposal: ReviewProposal, results: Decisions) =>
        projectLibrary(libraryRoot, review.queue, {
          ...decisions,
          ...results,
        }),
      ruleLimit,
      entryHref,
    };
  }

  const copyScope =
    surface === "browse" && entry && !addressUnavailable
      ? webBase + home + "/" + entry.id
      : undefined;
  const clipboard = useSampleCopy(phone, copyScope);
  const [copiedEntry, setCopiedEntry] = useState<string>();

  function onAction(action: string) {
    if (
      linkedLibrary?.space &&
      entry?.attachments?.some(({ href }) => href === action) &&
      action.startsWith(home + "/")
    ) {
      navigateStory(action);
      return;
    }
    if (action === "/copy-link") {
      if (!entry || copyScope === undefined) return;
      const link = sampleKnowledgeCopy(
        webBase,
        scopedNavigation.spaceId,
        root,
        location,
        session.knowledgeAliasOwner,
      );
      if (!link) return;
      publishLibrary();
      void clipboard.copy(link).then((copied) => {
        if (copied) setCopiedEntry(copyScope);
      });
      return;
    }
    const details: Record<string, Destination> = {
      "/new-entry": { title: "New entry", detail: folder.name },
      "/new-folder": { title: "Choose a folder", detail: "New folder" },
      "/history": {
        title: "History",
        detail: entry?.approver
          ? `${entry.name} · Approved by ${entry.approver.name}, ${entry.approver.date}`
          : entry?.name,
      },
      "/edit": { title: "Edit entry", detail: entry?.name },
      "/entry-reads": {
        title: "Agent reads",
        detail: entry
          ? `${String(totalReads(entry))} reads in ${String(entry.readsInTasks ?? 0)} tasks, last 14 days`
          : undefined,
      },
      "/fix-links": { title: "Fix links", detail: entry?.name },
      "/spaces": { title: "Spaces" },
      "/sign-out": { title: "Signed out" },
      "/connect": { title: "Connect your tool" },
    };
    setDestination(details[action] ?? { title: action });
  }

  function navigate(href: string) {
    const address = new URL(href, "https://lorebay.example.com");
    const pathname = address.pathname.replace(/\/$/, "");
    if (
      (linkedLibrary?.space &&
        pathname !== home &&
        !pathname.startsWith(home + "/")) ||
      (routedFrame &&
        (pathname === personalSettingsLinks.settings ||
          pathname === personalSettingsLinks.profile))
    ) {
      navigateStory(href);
      return;
    }
    const view = address.searchParams.get("view");
    const order = address.searchParams.get("sort");
    const search = address.searchParams.get("q") ?? "";
    const knownOrder =
      order === "recent" || order === "reads" || order === "attention"
        ? order
        : undefined;
    if (pathname === home && view === "review" && fixture.canReview) {
      openReview();
      return;
    }
    if (pathname === home && view === "health") {
      setSurface("health");
      return;
    }
    if (pathname === home || pathname.startsWith(`${home}/`)) {
      const location =
        view === "rules"
          ? { path: [syntheticRulesFolderId] }
          : spaceKnowledgeLocation(
              root,
              pathname === home
                ? []
                : pathname.slice(home.length + 1).split("/"),
            );
      if (!location) {
        if (linkedLibrary?.space) navigateStory(href);
        else onAction(href);
        return;
      }
      changeLocation({ ...location, order: knownOrder });
      setQuery(cutQuery(search));
      return;
    }
    onAction(href);
  }

  function followStoryLink(event: MouseEvent<HTMLElement>) {
    if (
      event.defaultPrevented ||
      event.button !== 0 ||
      event.ctrlKey ||
      event.altKey ||
      event.metaKey ||
      event.shiftKey
    )
      return;
    const link =
      event.target instanceof Element ? event.target.closest("a") : null;
    const href = link?.getAttribute("href");
    if (!href?.startsWith("/") || href.startsWith("//")) return;
    event.preventDefault();
    navigate(href);
  }

  const reviewSlot = surface === "review" && (
    <ReviewView
      {...scopedNavigation}
      proposals={queue}
      decisions={decisions}
      approveAll={state === "review-withdrawn" ? false : undefined}
      renderChangeAction={
        state === "review-withdrawn"
          ? () => (
              <Button
                variant="secondary"
                size={phone ? "touch" : "md"}
                onClick={() => {}}
              >
                Erase for good…
              </Button>
            )
          : undefined
      }
      initial={target}
      initialChangeId={commentRecord?.primary?.id}
      otherWaits={review.others.map(({ hours }) => hours)}
      phone={phone}
      opening={target === review.initial ? review.opening : { viewed: [] }}
      hiddenRules={review.hiddenRules}
      context={reviewContext}
      onTakeBack={() => Promise.resolve(undefined)}
      onNotMe={sampleProposalNotMe}
      onEntry={openEntry}
      onBack={() => {
        setSurface("browse");
      }}
      onSettle={(_, result) => {
        setDecisions((previous) => ({ ...previous, ...result }));
      }}
      commentsFor={
        commentScenario
          ? (proposal, change) => {
              if (proposal.id !== commentRecord?.proposalId) return undefined;
              if (change.id === commentRecord.primary?.id)
                return proposalComments.record;
              if (change.id === commentRecord.before?.id) return beforeComments;
              if (change.id === commentRecord.after?.id) return afterComments;
            }
          : undefined
      }
    />
  );

  return (
    <div onClick={followStoryLink}>
      <SampleAppFrame
        origin={{ session, phone, access: routedReader?.access }}
        {...frame}
        area="spaces"
        section={addressUnavailable ? undefined : "knowledge"}
        spaceId={addressUnavailable ? undefined : space.id}
        breadcrumb={
          addressUnavailable
            ? undefined
            : {
                ancestors: [
                  { label: space.name, href: space.href },
                  ...(surface !== "browse"
                    ? [{ label: "Knowledge", href: home }]
                    : !phone
                      ? levels.slice(0, -1).map((level, index) => ({
                          label: level.name,
                          href: folderHref(trail.slice(0, index)),
                        }))
                      : []),
                ],
                current:
                  surface === "review"
                    ? "Review"
                    : surface === "health"
                      ? "Needs a look"
                      : !phone && trail.length
                        ? folder.name
                        : "Knowledge",
              }
        }
        onNavigate={navigate}
        onCreateSpace={() => {
          onAction("Create a space");
        }}
        onSignOut={() => {
          onAction("/sign-out");
        }}
        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}

        scrollPhoneWorkspace={phone}
        phonePage="full"
      >
        {surface === "health" ? (
          <HealthStoryView
            scenario={state === "health-empty" ? "empty" : "default"}
            phone={phone}
            onOpenEntry={openEntry}
            {...scopedNavigation}
            onBack={() => {
              setSurface("browse");
            }}
          />
        ) : (
          <KnowledgeView
            {...scopedNavigation}
            review={reviewSlot || undefined}
            root={root}
            activity={state !== "activity-hidden"}
            location={location}
            query={query}
            search={{
              state: "ready",
              words: query.trim(),
              page: 1,
              hits: searchSample(folder, levels, query),
            }}
            phone={phone}
            spacePageLayout
            versionCount={2}

            edge={libraryEdges.has(edge) ? edge : undefined}
            waiting={waiting}
            entryComments={
              state === "reference" &&
              location.entryId === commentExamples.entry.id
                ? { entryId: commentExamples.entry.id, record: entryDiscussion }
                : undefined
            }
            own={
              state === "own"
                ? { waiting: 1, redo: 0 }
                : state === "own-redo"
                  ? { waiting: 0, redo: 1 }
                  : undefined
            }
            spaceName={space.name}
            personalContext={personalContext}
            asOf={knowledgeDate}
            canReview={fixture.canReview}
            canEdit={fixture.canEdit}
            canFix={fixture.canFix}
            entryActions={
              state === "removed"
                ? [{ id: "/erase", label: "Erase for good" }]
                : undefined
            }
            empty={fixture.isEmpty}
            onConnectTool={
              state === "empty-connect"
                ? () => {
                    onAction("/connect");
                  }
                : undefined
            }
            ruleLimitAttempt={
              state === "rules-over-limit"
                ? { required: 7, remaining: 0 }
                : undefined
            }
            limitLineEnd={limitLineEnd}
            ruleUse={Number(
              ((ruleLimit.used / ruleLimit.max) * 100).toFixed(2),
            )}
            onLocation={changeLocation}
            onRetry={() => {
              setEdge("default");
            }}
            onAction={onAction}
            onQuery={(typed) => {
              setQuery(cutQuery(typed));
            }}
            onReview={openReview}
            changeLink={
              fixture.canReview
                ? {
                    label: "Review",
                    href: "#change",
                    open: () => {
                      openReview(entry);
                    },
                  }
                : undefined
            }
            onHealth={() => {
              setSurface("health");
            }}
            onFix={(item: Entry) => {
              if (item.flag === "review-due")
                mark([item.id], {
                  namespace: scopedNavigation.namespace,
                  spaceId: scopedNavigation.spaceId,
                  operation: "mark_up_to_date",
                });
              else onAction("/fix-links");
            }}
          />
        )}
      </SampleAppFrame>
      {copyScope !== undefined && clipboard.fallback}
      {copyScope !== undefined && copiedEntry === copyScope && (
        <p role="status">Link copied.</p>
      )}
      {destination && (
        <Dialog
          open
          presentation={phone ? "sheet" : "dialog"}
          onOpenChange={(open) => {
            if (!open) setDestination(undefined);
          }}
        >
          <DialogBackdrop />
          <DialogContent>
            <DialogHeader>
              <DialogTitle>{destination.title}</DialogTitle>
              {destination.detail && (
                <DialogDescription>{destination.detail}</DialogDescription>
              )}
            </DialogHeader>
            <DialogClose
              render={
                <Button variant="secondary" size={phone ? "touch" : "md"} />
              }
            >
              Close
            </DialogClose>
          </DialogContent>
        </Dialog>
      )}
    </div>
  );
}
