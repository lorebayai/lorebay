import type { Search } from "./query-values";
import { TaskRoute, type TaskParams } from "./task";

export default function TaskPanelPage({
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
