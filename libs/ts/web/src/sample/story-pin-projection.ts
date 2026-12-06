import { routePath } from "../routes";
import {
  entriesIn,
  entryAddress,
  knowledgeHref,
  levelsAt,
} from "../views/spaces/knowledge/library/model";
import { addressedGoalLive } from "./goal-live";
import { world } from "@lorebay/ui/story-data";
import { sampleFileAddress } from "./file-address";
import { hasSpaceKnowledgeFile, spaceKnowledgeRoot } from "./knowledge";
import { goalAfterMemberChange } from "./space-access";
import { addressedGoal } from "./space-goals";
import {
  membersOf,
  currentFileRecords,
  currentStoryTaskLive,
  roomTaskRecords,
  spaceTaskAt,
  type StorySession,
} from "./space-story-route";
import type { TaskAuthority } from "./space-tasks";
import {
  goalLivePin,
  goalPin,
  knowledgePin,
  taskLivePin,
} from "./story-pin-records";
import type { PinRecord, SavedPin } from "./story-pins";

type Space = { id: string; name: string; href: string };

export function currentStoryKnowledgeFile(
  session: StorySession,
  spaceId: string,
  readerId: string,
  href: string,
) {
  const root =
    session.knowledge[`${readerId}:${spaceId}`] ?? spaceKnowledgeRoot(spaceId);
  const known = world.files.find(
    (file) =>
      file.space === spaceId &&
      file.directory.startsWith("knowledge/") &&
      sampleFileAddress(file) === href,
  );
  return known
    ? hasSpaceKnowledgeFile(root, known)
    : entriesIn(root).some(
        ({ removed, proposed, attachment }) =>
          !removed && !proposed && attachment?.href === href,
      );
}

export function storyFilePinReadable(
  session: StorySession,
  readerId: string,
  pin: PinRecord,
) {
  const attachment = pin.knowledgeAttachmentHref;
  if (pin.kind !== "file" || !attachment) return true;
  if (!currentStoryKnowledgeFile(session, pin.space, readerId, attachment))
    return false;
  const href = pin.tile?.href.split(/[?#]/u)[0] ?? attachment;
  const addressed = session.addressedFileSession(readerId).records;
  const file = addressed[href] ?? addressed[attachment];
  return (
    !file ||
    (!file.removed &&
      file.versions.some(
        ({ deleted, number }) => !deleted && number === pin.version,
      ))
  );
}

export function currentStoryGoal(
  session: StorySession,
  space: Space,
  reader: TaskAuthority,
  key: string,
) {
  const members = membersOf(session, space.id);
  const canonicalSpace = routePath("space", {
    namespace: "rowanfield",
    space: space.id,
  });
  const collection =
    members.findings.collection(space.href) ??
    members.findings.collection(canonicalSpace);
  const goal = collection
    ? collection.goals.find((record) => record.key === key)
    : addressedGoal(
        canonicalSpace + "/goals/" + key,

        reader.writable,
        reader.name,
      );
  if (!goal) return;
  const current = goalAfterMemberChange(goal, members.state, reader.name);
  return members.findings.read(current) ?? current;
}

export function currentStoryPinEntry(
  session: StorySession,
  space: Space,
  readerId: string,
  reader: TaskAuthority,
  id: string,
) {
  const root =
    session.knowledge[`${readerId}:${space.id}`] ??
    spaceKnowledgeRoot(space.id);
  const entry = entriesIn(root).find(
    (entry) =>
      entry.id === id &&
      !entry.removed &&
      (!entry.proposed || reader.role !== "Viewer"),
  );
  if (!entry) return;
  const address = entryAddress(root, entry.id);
  if (address)
    return knowledgePin(
      entry,
      knowledgeHref(
        space.href + "/knowledge",
        levelsAt(root, address.path),
        entry,
      ),
      space.id,
    );
}

export function currentStoryOutlinePin(
  session: StorySession,
  space: Space,
  reader: TaskAuthority,
  pin: PinRecord,
) {
  const [, section, key] = pin.id.split("/");
  if (!key) return;
  if (section === "goals") {
    const goal = currentStoryGoal(session, space, reader, key);
    const scene = goal && addressedGoalLive(goal, "");
    if (scene)
      return goalLivePin(
        { ...scene, goalHref: space.href + "/goals/" + key },
        space.id,
      );
  } else if (section === "tasks") {
    const task = spaceTaskAt(
      routePath("task", { namespace: "rowanfield", space: space.id, key }),
      reader,
      currentFileRecords(session),
      roomTaskRecords(session, space.id, reader),
    )?.task;
    const { taskLive } = currentStoryTaskLive(
      session,
      space,
      key,
      null,
      task,
      reader,
      true,
    );
    if (taskLive)
      return taskLivePin(
        { ...taskLive, liveHref: space.href + "/tasks/" + key + "/live" },
        space.id,
      );
  }
}

export function projectStoryPinRecords(
  session: StorySession,
  space: Space,
  readerId: string,
  reader: TaskAuthority,
  pins: readonly SavedPin[],
) {
  function currentRecord(pin: SavedPin) {
    switch (pin.kind) {
      case "goal": {
        const goal = currentStoryGoal(session, space, reader, pin.id);
        if (goal)
          return goalPin(
            { ...goal, href: space.href + "/goals/" + goal.key },
            space.id,
          );
        return;
      }
      case "entry":
        return currentStoryPinEntry(session, space, readerId, reader, pin.id);
      case "live-view":
        return currentStoryOutlinePin(session, space, reader, pin);
    }
  }

  return pins.flatMap<SavedPin>((pin) => {
    if (pin.kind === "file" || pin.kind === "link")
      return storyFilePinReadable(session, readerId, pin) ? [pin] : [];
    const current = currentRecord(pin);
    if (!current?.tile) return [];
    return [
      {
        ...pin,
        title: current.title,
        tile: { ...current.tile, space: { id: space.id, name: space.name } },
      },
    ];
  });
}
