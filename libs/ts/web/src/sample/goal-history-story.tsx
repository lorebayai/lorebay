import { matchRoute, routePath } from "../routes";
import { requiredFixture } from "./required-fixture";
import { world } from "@lorebay/ui/story-data";
import { sampleNavigation } from "./frame";
import { SampleRouteScope } from "./sample-destination";
import { withStoryPins } from "./story-pin-controls";
import {
  GoalHistoryView,
  type GoalHistoryChapter,
  type GoalHistoryViewProps,
} from "../views/spaces/goals/goal-page/goal-history-view";
import { SampleAppFrame } from "./frame-search";
import type { GoalListGoal } from "../views/spaces/goals/goals-list/goals-list-model";
import { useContext, useEffect, useRef, useState } from "react";
import {
  currentSpaceFrame,
  SpaceStoryDestination,
  SpaceStoryLinks,
  useSpaceStoryNavigation,
  useSpaceStoryReader,
  useSpaceStorySession,
} from "./space-story-route";
import { sharedFrame } from "./frame";
import { resultThumbnail } from "./space-files-data";
import {
  addressState,
  historySample,
  historyEventId,
  sampleSpaceNotice,
  spaceStoryViewer,
  spaceActor,
  spacesAddress,
} from "./spaces-shared";

function GoalHistoryScenario({
  state = "default",
  phone = false,

  addressedChapter,
  addressedGoal,
}: {
  state?: string;
  phone?: boolean;

  addressedChapter?: string;
  addressedGoal?: GoalListGoal;
}) {
  const seed = historySample(state);
  const sample = addressedGoal
    ? {
        ...seed,
        title: addressedGoal.title,
        goalHref: addressedGoal.href,
        spaceId: addressedGoal.href.split("/")[2],
        chapters: seed.goalHref === addressedGoal.href ? seed.chapters : [],
        status: {
          label:
            addressedGoal.finished ?? addressedGoal.health ?? seed.status.label,
          tone:
            addressedGoal.finished === "Achieved"
              ? ("on" as const)
              : seed.status.tone,
        },
      }
    : seed;
  const unavailableEventLink = state === "unavailable-event-link";
  const linkedChapter =
    state === "linked-chapter" || unavailableEventLink
      ? sample.chapters[1]?.id
      : undefined;
  const fallbackChapter = addressedChapter || linkedChapter;
  const [active, setActive] = useState(fallbackChapter);
  const [copied, setCopied] = useState("");
  const [recovered, setRecovered] = useState(false);
  const linkSession = useSpaceStorySession();
  const inheritedReader = useSpaceStoryReader();
  const [destination, setDestination] = useSpaceStoryNavigation();
  const [shortcuts, setShortcuts] = useState(true);
  const initial = useRef(active);
  const selectRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (initial.current) {
      selectRef.current?.scrollIntoView({ block: "start" });
      selectRef.current?.focus({ preventScroll: true });
    }
  }, []);

  function go(href: string) {
    setDestination(href);
  }

  const ready =
    state === "failed" && !recovered
      ? "error"
      : active && !sample.chapters.some(({ id }) => id === active)
        ? "unknown"
        : addressState(state);
  const activeSpace = sharedFrame.spaces.find(
    ({ id }) => id === sample.spaceId,
  );
  const goal = matchRoute(sample.goalHref)?.params;
  const goalKey = requiredFixture(goal?.key, sample.title);
  const spaceId = requiredFixture(sample.spaceId ?? goal?.space, sample.title);
  const chapters = sample.chapters.map((chapter): GoalHistoryChapter => ({
    id: chapter.id,
    actor: spaceActor(chapter.author),
    dates: chapter.dates,
    summary: chapter.summary,
    title: chapter.title,
    href:
      routePath("goal_live", {
        namespace: world.org.slug,
        space: spaceId,
        key: goalKey,
      }) + `?at=${chapter.id.replace("chapter-", "ch")}`,
    events: chapter.events.map((event, index) => ({
      id: event.time,
      actor: spaceActor(event.author, event.person),
      time: event.time,
      text: event.text,
      terms: event.version
        ? `Terms, version ${String(event.version)}`
        : undefined,
      quote: event.quote,
      href:
        unavailableEventLink && chapter.id === linkedChapter && index === 0
          ? ""
          : routePath("goal_live", {
              namespace: world.org.slug,
              space: spaceId,
              key: goalKey,
            }) +
            `?at=${chapter.id.replace("chapter-", "ch")}#${historyEventId(chapter.id, event.time)}`,
    })),
    result: chapter.result
      ? {
          label: `${chapter.result.title}, version ${String(chapter.result.version)}`,
          preview: resultThumbnail(chapter.result),
        }
      : undefined,
  }));
  const months = [...new Set(sample.chapters.map((chapter) => chapter.month))];
  const routeScope = useContext(SampleRouteScope);
  const scope = {
    navigation: sampleNavigation({ ...sharedFrame, ...routeScope }, go),
    namespace: world.org.slug,
    spaceId,
    spaceSlug: requiredFixture(goal?.space, sample.title),
    goalKey: goalKey,
    goalId: goalKey,
  };
  const view: GoalHistoryViewProps = {
    ...scope,
    ...(ready === "ready"
      ? {
          state: ready,
          title: sample.title,
          record: { id: goalKey, key: goalKey, spaceId },
          status: sample.status,
          goalHref: sample.goalHref,
          count: `${String(chapters.length)} ${chapters.length === 1 ? "chapter" : "chapters"}`,
          recent: chapters.filter(
            (chapter) =>
              sample.chapters.find((record) => record.id === chapter.id)
                ?.month === "November",
          ),
          earlier: months
            .filter((month) => month !== "November")
            .map((month) => {
              const group = chapters.filter(
                (chapter) =>
                  sample.chapters.find((record) => record.id === chapter.id)
                    ?.month === month,
              );
              return {
                month,
                label: `${String(group.length)} chapters`,
                chapters: group,
              };
            }),
        }
      : ready === "error"
        ? {
            state: ready,
            onRetry: () => {
              setRecovered(true);
            },
          }
        : { state: ready }),

    phone,
    selection: active,
    onSelect: (id) => {
      setActive(id);
    },
    initialChapterRef: selectRef,
    onCopyChapter: () => {
      setCopied("Chapter link copied");
    },
    receipt: copied,
    notice: sampleSpaceNotice(state, {
      retry: () => {
        setRecovered(true);
      },
      recovered,
    }),
    onBack: () => {
      go(spacesAddress);
    },
  };
  const available =
    ready === "ready" || ready === "loading" || ready === "error";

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
        readOnly={state.startsWith("read-only")}
      />
    );
  return (
    <SpaceStoryLinks navigate={setDestination}>
      <SampleAppFrame
        origin={{ session: linkSession, phone }}
        {...sharedFrame}
        {...currentSpaceFrame(
          linkSession,
          sharedFrame,
          undefined,
          (inheritedReader?.viewer ?? spaceStoryViewer(state)).name,
        )}
        viewer={inheritedReader?.viewer ?? spaceStoryViewer(state)}

        area="spaces"
        spaceId={available ? activeSpace?.id : undefined}
        section={available ? "goals" : undefined}
        spacePageLayout={available}
        phonePage={phone ? "full" : undefined}
        breadcrumb={
          available
            ? {
                ancestors: [
                  ...(activeSpace
                    ? [{ label: activeSpace.name, href: activeSpace.href }]
                    : []),
                  ...(activeSpace
                    ? [{ label: "Goals", href: activeSpace.href + "/goals" }]
                    : []),
                  ...(ready === "ready"
                    ? [{ label: sample.title, href: sample.goalHref }]
                    : []),
                ],
                current: "History",
              }
            : undefined
        }

        singleKeyShortcuts={shortcuts}
        onSingleKeyShortcutsChange={setShortcuts}
        onNavigate={go}
        onSignOut={() => {
          go(routePath("sign_in"));
        }}
      >
        <GoalHistoryView {...view} />
      </SampleAppFrame>
    </SpaceStoryLinks>
  );
}

export const GoalHistoryStory = withStoryPins(GoalHistoryScenario);
