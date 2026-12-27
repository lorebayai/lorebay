import { withAreas } from "../messages";
import type { Search } from "./query-values";
import { TaskRoute, type TaskParams } from "./task";

function TaskPanelPage({
  params,
  searchParams,
}: {
  params: Promise<TaskParams>;
  searchParams?: Promise<Search>;
}) {
  return (
    <TaskRoute params={params} searchParams={searchParams} layout="panel" />
  );
}

export default withAreas(
  [
    "comments",
    "web.fileAttribution",
    "ui.diffView",
    "ui.files",
    "ui.goals",
    "knowledge",
    "web.focusedRequest",
    "web.requestReview",
    "requests",
    "web.spaces",
    "tasks",
    "web.taskFiles",
    "web.taskOffer",
  ],
  TaskPanelPage,
);
