"use client";

import type { KindActor } from "@lorebay/ui/kind-mark";
import { useRouter } from "next/navigation";
import { useMemo } from "react";
import type { RouteNavigation } from "../../shell/route-navigation";
import { PersonalNamespaceUpdatesView } from "../../views/catch-up/catch-up/personal-namespace/personal-namespace-updates-view";
import type { Activity } from "../../views/catch-up/notifications/inbox/activity";
import { activityTime } from "./inbox-projection";
import { usePhone } from "./use-phone";

export function PersonalNamespaceUpdatesClient({
  title,
  rows,
  unreadIds,
  orgActor,
  readAt,
  timeZone,
  locale,
  navigation,
  webBase,
  hasMore,
  inboxHref,
}: {
  title: string;
  rows: readonly Activity[];
  unreadIds: readonly string[];
  orgActor: KindActor;
  readAt: number;
  timeZone: string;
  locale: string;
  navigation: RouteNavigation;
  webBase: string;
  hasMore?: boolean;
  inboxHref?: string;
}) {
  const router = useRouter();
  const phone = usePhone();
  const unread = useMemo(() => new Set(unreadIds), [unreadIds]);
  const actors = useMemo(() => ({ [orgActor.name]: orgActor }), [orgActor]);
  const pushed = {
    ...navigation,
    onNavigate: (href: string) => {
      router.push(href);
    },
  };
  return (
    <PersonalNamespaceUpdatesView
      title={title}
      rows={rows}
      unread={unread}
      actors={actors}
      org={orgActor}
      readTime={(minutes) => activityTime(locale, readAt, minutes, timeZone)}
      navigation={pushed}
      webBase={webBase}
      phone={phone}
      hasMore={hasMore}
      inboxHref={inboxHref}
    />
  );
}
