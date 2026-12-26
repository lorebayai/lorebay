"use client";

import { LoadingTask } from "../../views/spaces/tasks/task-page/task-loading";
import { usePhone } from "./use-phone";

export default function TaskLoading() {
  return <LoadingTask phone={usePhone()} decision={false} />;
}
