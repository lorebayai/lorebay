"use client";

import { SpacePageLoading } from "@lorebay/ui/space-list";
import { useSyncExternalStore } from "react";

const phoneMedia = "(width <= 760px)";

function subscribePhone(notify: () => void) {
  const media = matchMedia(phoneMedia);
  media.addEventListener("change", notify);
  return () => {
    media.removeEventListener("change", notify);
  };
}

export function useTasksPhone() {
  return useSyncExternalStore(
    subscribePhone,
    () => matchMedia(phoneMedia).matches,
    () => false,
  );
}

export default function TasksLoading() {
  return <SpacePageLoading page="tasks" release={0} phone={useTasksPhone()} />;
}
