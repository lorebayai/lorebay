import { TaskRoute, type TaskParams } from "./task";

export default function TaskPanelPage({
  params,
}: {
  params: Promise<TaskParams>;
}) {
  return <TaskRoute params={params} layout="panel" />;
}
