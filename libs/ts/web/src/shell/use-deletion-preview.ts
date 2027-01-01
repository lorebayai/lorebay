"use client";

import { useEffect, useState } from "react";
import type { DeletionPreviewRead } from "../views/account/accounts/profile/model";

export function useDeletionPreview(
  viewerId: string,
  reading: DeletionPreviewRead,
  open: boolean,
  refresh: () => void,
) {
  const [previous, setPrevious] = useState({ viewerId, reading });
  if (
    previous.viewerId !== viewerId ||
    (!reading.deletionReadFailed &&
      (previous.reading.deletion !== reading.deletion ||
        previous.reading.deletionRefusal !== reading.deletionRefusal ||
        previous.reading.deletionRefusalOrgs !== reading.deletionRefusalOrgs))
  ) {
    setPrevious({ viewerId, reading });
  }
  const current =
    reading.deletionReadFailed &&
    open &&
    previous.viewerId === viewerId &&
    previous.reading.deletionRefusalOrgs?.length
      ? previous.reading
      : reading;
  const hasBlockers = Boolean(current.deletionRefusalOrgs?.length);
  useEffect(() => {
    if (!open || !hasBlockers) return;
    let away = false;
    const leave = () => {
      away = true;
    };
    const check = () => {
      if (!away || document.hidden) return;
      away = false;
      refresh();
    };
    const visibility = () => {
      if (document.hidden) leave();
      else check();
    };
    window.addEventListener("blur", leave);
    window.addEventListener("focus", check);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      window.removeEventListener("blur", leave);
      window.removeEventListener("focus", check);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [hasBlockers, open, refresh]);
  return current;
}
