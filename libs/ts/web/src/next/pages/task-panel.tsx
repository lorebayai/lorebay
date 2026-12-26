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
    "web.comments",
    "ui.diffView",
    "ui.files",
    "goals",
    "knowledge",
    "web.requestStepUp",
    "requests",
    "spaces",
    "web.tasks",
  ],
  TaskPanelPage,
);
