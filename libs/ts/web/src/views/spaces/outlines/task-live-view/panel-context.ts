import type { OverlayLifecycle } from "../../../../shell/overlay-presence";
import type { RoadActor } from "@lorebay/ui/goal-live-road";
import type {
  TaskLiveChapter,
  TaskLiveFile,
  TaskLiveRecord,
  TaskLiveSelection,
  TaskLiveViewProps,
} from "./model";

export type TaskPanelContext = TaskLiveViewProps & {
  target: TaskLiveSelection;
  open: (target: TaskLiveSelection) => void;
  close: () => void;
  openChapter: (id: string) => void;
  actor: (name: string, harness?: string) => RoadActor;
  returnFocus: () => HTMLElement | null;
  lifecycle?: OverlayLifecycle;
  records: ReadonlyMap<
    string,
    { record: TaskLiveRecord; chapter: TaskLiveChapter }
  >;
  latest: ReadonlyMap<
    string,
    { record: TaskLiveRecord; chapter: TaskLiveChapter }
  >;
  files: ReadonlyMap<string, TaskLiveFile>;
};

export function recordAddress(id: string, revision: number) {
  return `${id}:${String(revision)}`;
}
