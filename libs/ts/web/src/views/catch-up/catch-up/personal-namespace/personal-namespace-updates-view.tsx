"use client";

import { useTranslations } from "#translator";
import { EmptyState } from "@lorebay/ui/empty-state";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { PageHeader } from "@lorebay/ui/page-header";
import { useContext, useId } from "react";
import {
  AppFrame,
  FrameWebBase,
  type AppFrameProps,
} from "../../../../shell/app-frame";
import { FrameOfflineNotice } from "../../../../shell/frame-offline-notice";
import {
  allowedRouteHref,
  routeIsVisible,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type {
  Activity,
  ReadActivityTime,
} from "../../notifications/inbox/activity";
import { AllList } from "../../notifications/inbox/all";
import styles from "./personal-namespace-updates-view.module.css";

const noPending = new Set<string>();
const noSpaces: Readonly<Record<string, { name: string; href: string }>> = {};

export type PersonalNamespaceUpdatesViewProps = {
  title: string;
  rows: readonly Activity[];
  unread: ReadonlySet<string>;
  actors: Readonly<Record<string, KindActor>>;
  org?: KindActor;
  readTime: ReadActivityTime;
  navigation: RouteNavigation;
  webBase?: string;
  phone?: boolean;
  inboxHref?: string;
  frame?: Omit<AppFrameProps, "children" | "area">;
};

function PersonalUpdatesBody({
  title,
  rows,
  unread,
  actors,
  org,
  readTime,
  navigation,
  webBase,
  phone = false,
  inboxHref,
}: Omit<PersonalNamespaceUpdatesViewProps, "frame">) {
  const t = useTranslations();
  const headingId = useId();
  const resolvedInbox = allowedRouteHref(
    webBase ?? "",
    navigation,
    inboxHref,
    "inbox",
  );
  return (
    <section className={styles.page} data-phone={phone || undefined}>
      <PageHeader title={title} />
      <FrameOfflineNotice />
      <section className={styles.section} aria-labelledby={headingId}>
        <h2 id={headingId} className={styles.heading}>
          {t("web.catchUp.personalUpdates.heading")}
        </h2>
        {rows.length > 0 ? (
          <AllList
            rows={rows}
            phone={phone}
            actors={actors}
            org={org}
            spaces={noSpaces}
            readTime={readTime}
            unread={unread}
            readPending={noPending}
            rowHref={(item) =>
              allowedRouteHref(
                webBase ?? "",
                navigation,
                item.href,
                undefined,
                {
                  spaceId: item.space,
                },
              ) ?? resolvedInbox
            }
            onNavigate={navigation.onNavigate}
          />
        ) : (
          <EmptyState
            reason="seal"
            title={t("web.catchUp.personalUpdates.emptyTitle")}
            description={null}
          />
        )}
      </section>
    </section>
  );
}

export function PersonalNamespaceUpdatesView(
  props: PersonalNamespaceUpdatesViewProps,
) {
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const navigation = {
    ...props.navigation,
    restrictedTo:
      props.navigation.restrictedTo === undefined
        ? props.frame?.restrictedTo
        : props.navigation.restrictedTo,
    spaces: props.navigation.spaces ?? props.frame?.spaces,
    onNavigate: props.navigation.onNavigate ?? props.frame?.onNavigate,
  };
  if (!routeIsVisible(navigation, "namespace")) return null;
  if (!props.frame) {
    return (
      <PersonalUpdatesBody {...props} navigation={navigation} webBase={base} />
    );
  }
  return (
    <FrameWebBase.Provider value={base}>
      <AppFrame
        {...props.frame}
        area="spaces"
        title={props.title}
        spaceId={undefined}
        section={undefined}
        breadcrumb={undefined}
        released={navigation.released}
        restrictedTo={navigation.restrictedTo}
        onNavigate={navigation.onNavigate ?? props.frame.onNavigate}
        onCreateSpace={undefined}
        phoneWorkspaceFooter={undefined}
        scrollPhoneWorkspace
        scrollDesktopNavigation
      >
        {({ compact }) => (
          <PersonalUpdatesBody
            {...props}
            navigation={navigation}
            webBase={base}
            phone={compact || props.phone}
          />
        )}
      </AppFrame>
    </FrameWebBase.Provider>
  );
}
