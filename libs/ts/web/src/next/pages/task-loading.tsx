"use client";

import { LoadingTask } from "../../views/spaces/tasks/task-page/edges";
import { useTasksPhone } from "./tasks-loading";

export default function TaskLoading() {
  return <LoadingTask phone={useTasksPhone()} decision={false} />;
}
