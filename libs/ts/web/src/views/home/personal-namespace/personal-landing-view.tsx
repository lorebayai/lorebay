"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { Card } from "@lorebay/ui/card";
import { Notice } from "@lorebay/ui/notice";
import { PageHeader } from "@lorebay/ui/page-header";
import { FrameOfflineNotice } from "../../../shell/frame-offline-notice";
import { Skeleton } from "@lorebay/ui/skeleton";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { useContext } from "react";
import { isReleased } from "../../../capabilities";
import { filled } from "../../../slots";
import { AppFrame, FrameWebBase } from "../../../shell/app-frame";
import { AddressStateView } from "../../../shell/not-found/address-state-view";
import {
  allowedRouteHref,
  routeIsVisible,
} from "../../../shell/route-navigation";
import { OfflineNotice, PageListState } from "../../../shell/state-view";
import type {
  PersonalLandingProps,
  PersonalUpdate,
} from "./personal-namespace-model";
import css from "./personal-landing.module.css";

function InboxUpdates({ updates }: { updates: readonly PersonalUpdate[] }) {
  const t = useTranslations();
  return (
    <section
      className={css.inboxUpdates}
      aria-labelledby="personal-inbox-updates"
    >
      <h2 id="personal-inbox-updates">
        {t("web.home.personalUpdates.heading")}
      </h2>
      {updates.map(({ id, title, detail }) => (
        <Notice key={id} tone="info" title={title}>
          {detail}
        </Notice>
      ))}
      {!updates.length && <p>{t("web.home.personalUpdates.emptyTitle")}</p>}
    </section>
  );
}

function PersonalLoading() {
  const t = useTranslations();
  return (
    <div className={css.landing} aria-busy="true">
      <VisuallyHidden render={<h1 />}>
        {t("web.home.personal.loading")}
      </VisuallyHidden>
      <Skeleton className={css.loadingHeading} />
      <Card className={css.loadingCard} aria-hidden="true">
        <Skeleton style={{ inlineSize: "54%" }} />
        <Skeleton style={{ inlineSize: "72%" }} />
        <Skeleton style={{ inlineSize: "61%" }} />
      </Card>
    </div>
  );
}

function PersonalContent(props: PersonalLandingProps) {
  const t = useTranslations();
  const { phone, navigation, location = "home" } = props;
  if (props.state === "loading") return <PersonalLoading />;
  if (props.state === "offline")
    return (
      <AddressStateView
        state="offline"
        phone={phone}
        onRetry={props.onRetry}
        detail={t("web.home.personal.offlineDetail")}
      />
    );
  if (props.state === "unknown" || props.state === "no-access")
    return (
      <AddressStateView
        state={props.state}
        phone={phone}
        backHref={allowedRouteHref(
          props.webBase ?? "",
          navigation,
          props.backHref,
        )}
        onNavigate={navigation.onNavigate}
      />
    );

  const offline = props.state === "offline-cached";
  const personalSpaces = isReleased("personal_spaces", navigation.released);
  // Anything beside the message, such as a banner or a Host's offer, keeps the normal layout.
  const noSurroundingContent =
    !(props.hasBanner ?? Boolean(props.inboxBanner)) &&
    !filled(location === "home" ? props.homeEmpty : props.spacesTabEmpty);
  const soloSetup =
    personalSpaces &&
    noSurroundingContent &&
    !props.updates?.length &&
    filled(props.firstSteps);
  const emptyPage =
    noSurroundingContent &&
    (personalSpaces ? !filled(props.emptyCard) : !props.updates?.length);
  return (
    <section
      className={css.landing}
      data-page-column={emptyPage ? "reading" : undefined}
      data-empty={emptyPage || undefined}
      data-phone={phone || undefined}
    >
      {soloSetup ? null : personalSpaces ? (
        <PageHeader
          className={css.header}
          title={
            location === "home"
              ? t("web.home.personal.homeTitle")
              : t("web.home.personal.allSpacesTitle")
          }
        />
      ) : (
        <h1 className={css.homeHeading}>
          {t("web.home.personal.noSpacesTitle")}
        </h1>
      )}
      {offline ? (
        <OfflineNotice onRetry={props.onRetry} />
      ) : (
        <FrameOfflineNotice />
      )}
      {props.inboxBanner}
      {soloSetup ? (
        <div className={css.firstSteps}>{props.firstSteps}</div>
      ) : personalSpaces ? (
        filled(props.emptyCard) ? (
          props.emptyCard
        ) : (
          <PageListState
            title={t("web.home.personal.noSpacesTitle")}
            line={
              isReleased("goal_page", navigation.released)
                ? t("web.home.personal.createLineGoal")
                : t("web.home.personal.createLine")
            }
            actionContent={
              props.onCreateSpace && (
                <Button
                  size={phone ? "touch" : "lg"}
                  // The banner holds the view's one primary action.
                  variant={
                    (props.hasBanner ?? Boolean(props.inboxBanner))
                      ? "secondary"
                      : "primary"
                  }
                  disabled={offline}
                  onClick={props.onCreateSpace}
                >
                  {t("web.home.personal.createSpace")}
                </Button>
              )
            }
          />
        )
      ) : (
        <InboxUpdates updates={props.updates ?? []} />
      )}
      {location === "home" ? props.homeEmpty : props.spacesTabEmpty}
    </section>
  );
}

/** Draws an empty personal namespace in Home or the Spaces workspace. */
export function PersonalLandingView(props: PersonalLandingProps) {
  const t = useTranslations();
  const inheritedBase = useContext(FrameWebBase);
  const base = props.webBase ?? inheritedBase;
  const { frame, location = "home", navigation: suppliedNavigation } = props;
  const navigation = {
    ...suppliedNavigation,
    restrictedTo:
      suppliedNavigation.restrictedTo === undefined
        ? frame?.restrictedTo
        : suppliedNavigation.restrictedTo,
    spaces: suppliedNavigation.spaces ?? frame?.spaces,
    onNavigate: suppliedNavigation.onNavigate ?? frame?.onNavigate,
  };
  if (!routeIsVisible(navigation, location === "home" ? "home" : "namespace"))
    return null;
  if (!frame) {
    const content = (
      <PersonalContent {...props} navigation={navigation} webBase={base} />
    );
    return location === "spaces" ? (
      <div className={css.workspace}>{content}</div>
    ) : (
      content
    );
  }
  return (
    <FrameWebBase.Provider value={base}>
      <AppFrame
        {...frame}
        area={location}
        title={
          location === "home"
            ? t("web.home.personal.homeTitle")
            : t("web.home.personal.spacesTitle")
        }
        spaceId={undefined}
        section={undefined}
        breadcrumb={undefined}
        released={navigation.released}
        restrictedTo={navigation.restrictedTo}
        onNavigate={navigation.onNavigate ?? frame.onNavigate}
        onCreateSpace={undefined}
        phoneWorkspaceFooter={undefined}
        scrollPhoneWorkspace
        scrollDesktopNavigation
      >
        {({ compact }) => (
          <div className={css.workspace}>
            <PersonalContent
              {...props}
              navigation={navigation}
              webBase={base}
              phone={compact || props.phone}
            />
          </div>
        )}
      </AppFrame>
    </FrameWebBase.Provider>
  );
}
