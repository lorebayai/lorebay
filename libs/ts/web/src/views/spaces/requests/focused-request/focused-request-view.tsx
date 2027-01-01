"use client";

import type { ProposalNotMeControl } from "../../../../api/proposal-decision";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import {
  Drawer,
  DrawerBackdrop,
  DrawerContent,
  DrawerTitle,
} from "@lorebay/ui/drawer";
import { Icon } from "@lorebay/ui/icon";
import { IconButton } from "@lorebay/ui/icon-button";
import type { KindActor } from "@lorebay/ui/kind-mark";
import { Link } from "@lorebay/ui/link";
import { Notice } from "@lorebay/ui/notice";
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { PhonePane } from "@lorebay/ui/request-pane";
import { useReadRestLabel } from "@lorebay/ui/read-first";
import { ArrowLeft, X } from "lucide-react";
import { useContext, useRef, useState, type ReactNode, type Ref } from "react";
import { FrameSingleKeys } from "../../../../shell/app-frame";
import {
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type {
  ClosedQuestion,
  Decide,
  HeldPick,
  Outcome,
  Receipt,
  Request,
  Settled,
} from "../request";
import { RequestDetail } from "../waiting-on-you/request-detail";
import type { KnowledgeReviewActions } from "../waiting-on-you/review-evidence";
import css from "./focused-request-view.module.css";

export interface FocusedRequestViewProps {
  variant: "page" | "drawer";
  open?: boolean;
  onClose?: () => void;
  request: Request;
  actor: KindActor;
  space?: { href: string; label: string };
  provenance: readonly ProvenanceSegment[];
  outcome?: Outcome;
  receipt?: Receipt;
  notice?: Receipt;
  held?: HeldPick;
  onUndo?: () => void;
  onDecision: (...details: Parameters<Decide>) => void;
  isDecisionAllowed: (verb: string) => boolean;
  actionsSuspended?: boolean;
  writesClosed?: boolean;
  answerSent?: boolean;
  answerMayHaveArrived?: boolean;
  navigation: RouteNavigation;
  phone: boolean;
  offline?: boolean;
  error?: string;
  recovery?: ReactNode;
  back?: { href: string; label: string };
  readOnlyHint?: string;
  shortcutsEnabled?: boolean;
  proposalNotMe?: ProposalNotMeControl;
  knowledgeReview?: KnowledgeReviewActions;
  settled?: Settled;
  /** A selector for where the drawer returns focus, if not to what had it. */
  finalFocus?: string;
  /** Set once an open question stops accepting answers while on screen. */
  closedQuestion?: ClosedQuestion;
}

const emptySettled: Settled = {};
const noop = () => {};

export function FocusedRequestRecovery({
  detail,
  unsentLabel,
  unsentText,
  busy = false,
  phone = false,
  onRetry,
}: {
  detail?: string;
  unsentLabel?: string;
  unsentText?: string;
  busy?: boolean;
  phone?: boolean;
  onRetry?: () => void;
}) {
  const t = useTranslations();
  return (
    <Notice
      tone={onRetry ? "danger" : undefined}
      variant="boxed"
      role={onRetry ? "alert" : undefined}
    >
      <div className={css.recovery} data-phone={phone || undefined}>
        <div className={css.recoveryCopy}>
          {detail && <span>{detail}</span>}
          {unsentText && (
            <span className={css.unsentText}>
              {t.rich("web.focusedRequest.focused.unsent", {
                hasLabel: unsentLabel ? "yes" : "no",
                label: unsentLabel ?? "",
                text: unsentText,
                bdi: (chunks) => <bdi>{chunks}</bdi>,
              })}
            </span>
          )}
        </div>
        {onRetry && (
          <Button
            size={phone ? "touch" : "sm"}
            loading={busy}
            onClick={onRetry}
          >
            {t("web.focusedRequest.focused.tryAgain")}
          </Button>
        )}
      </div>
    </Notice>
  );
}

/** The panel a request opens in: an end drawer on a computer, the whole screen on a phone. */
function RequestDrawerFrame({
  phone,
  open,
  title,
  back,
  onClose,
  bodyRef,
  finalFocus,
  children,
}: {
  phone: boolean;
  open: boolean;
  title: string;
  back?: string;
  onClose: () => void;
  bodyRef?: Ref<HTMLDivElement>;
  finalFocus?: string;
  children: ReactNode;
}) {
  const t = useTranslations();
  const drawerTitle = useRef<HTMLHeadingElement>(null);
  const backLabel = back ?? t("web.focusedRequest.focused.back");
  // The row may be gone, answered or never drawn; the Overview behind takes focus then.
  const returnFocus =
    finalFocus &&
    (() =>
      document.querySelector<HTMLElement>(finalFocus) ??
      document.querySelector<HTMLElement>("[data-overview-root]"));
  if (phone) {
    return (
      <PhonePane
        open={open}
        title={title}
        back={backLabel}
        close={onClose}
        bodyRef={bodyRef}
        finalFocus={returnFocus}
      >
        {children}
      </PhonePane>
    );
  }
  return (
    <Drawer
      side="end"
      open={open}
      onOpenChange={(next) => {
        if (!next) onClose();
      }}
    >
      <DrawerBackdrop />
      <DrawerContent
        className={css.sheet}
        initialFocus={() => drawerTitle.current}
        finalFocus={returnFocus}
      >
        <header className={css.header}>
          <DrawerTitle
            ref={drawerTitle}
            className={css.title}
            tabIndex={-1}
            inlineActions
          >
            {title}
          </DrawerTitle>
          <IconButton
            icon={X}
            label={t("web.focusedRequest.focused.close")}
            onClick={onClose}
          />
        </header>
        <div ref={bodyRef} className={css.drawerBody}>
          {children}
        </div>
      </DrawerContent>
    </Drawer>
  );
}

/** The panel of a request that couldn't be read. */
export function FailedRequestDrawer({
  phone,
  open,
  detail,
  back,
  onClose,
  onRetry,
  finalFocus,
}: {
  finalFocus?: string;
  phone: boolean;
  open: boolean;
  detail: string;
  back?: string;
  onClose: () => void;
  onRetry: () => void;
}) {
  const t = useTranslations();
  return (
    <RequestDrawerFrame
      phone={phone}
      open={open}
      title={t("web.focusedRequest.focused.request")}
      back={back}
      onClose={onClose}
      finalFocus={finalFocus}
    >
      <div className={css.failed} data-phone={phone || undefined}>
        <FocusedRequestRecovery
          detail={detail}
          phone={phone}
          onRetry={onRetry}
        />
      </div>
    </RequestDrawerFrame>
  );
}

export function FocusedRequestView({
  variant,
  open = true,
  onClose,
  request,
  actor,
  space,
  provenance,
  outcome,
  receipt,
  notice,
  held,
  onUndo,
  onDecision,
  isDecisionAllowed,
  actionsSuspended = false,
  writesClosed,
  answerSent,
  answerMayHaveArrived,
  navigation,
  phone,
  offline = false,
  error,
  recovery,
  back,
  readOnlyHint,
  shortcutsEnabled,
  knowledgeReview,
  proposalNotMe,
  settled = emptySettled,
  finalFocus,
  closedQuestion,
}: FocusedRequestViewProps) {
  const t = useTranslations();
  const readRestLabel = useReadRestLabel();
  const singleKeys = useContext(FrameSingleKeys);
  const answerScope = useRef<HTMLDivElement>(null);
  const [viewed, setViewed] = useState<readonly string[]>([]);

  const noAccess = closedQuestion?.reason === "no-access";
  const heading = t("web.focusedRequest.focused.request");
  const detailRequest =
    variant === "drawer" ? { ...request, targetRequestId: undefined } : request;
  const detailSpace = noAccess ? undefined : space;
  const closedBack = !closedQuestion
    ? undefined
    : variant === "drawer"
      ? onClose && (
          <Button onClick={onClose}>
            {t("web.focusedRequest.focused.close")}
          </Button>
        )
      : back && (
          <Button
            render={<a href={back.href} />}
            onClick={(event) => {
              followRouteLink(event, back.href, navigation.onNavigate);
            }}
          >
            {t("web.focusedRequest.focused.back")}
          </Button>
        );

  const detail = (
    <RequestDetail
      key={detailRequest.id}
      request={detailRequest}
      pageHeading={variant === "page"}
      shortcuts={shortcutsEnabled ?? singleKeys}
      answerScope={answerScope}
      actor={actor}
      space={detailSpace}
      provenance={provenance}
      outcome={outcome}
      receipt={receipt}
      notice={notice}
      held={held}
      onUndo={onUndo}
      onDecision={onDecision}
      isDecisionAllowed={isDecisionAllowed}
      actionsSuspended={actionsSuspended}
      writesClosed={writesClosed}
      answerSent={answerSent}
      answerMayHaveArrived={answerMayHaveArrived}
      navigation={navigation}
      viewed={viewed}
      onView={(changes) => {
        setViewed((current) => [...new Set([...current, ...changes])]);
      }}
      settled={settled}
      phone={phone}
      offline={offline}
      error={error}
      recovery={recovery}
      readOnlyHint={readOnlyHint}
      knowledgeReview={knowledgeReview}
      proposalNotMe={proposalNotMe}
      restLabel={variant === "page" ? readRestLabel : undefined}
      closed={closedQuestion}
      closedBack={closedBack}
    />
  );

  if (variant === "drawer") {
    return (
      <RequestDrawerFrame
        phone={phone}
        open={open}
        title={heading}
        back={closedQuestion ? undefined : back?.label}
        onClose={onClose ?? noop}
        bodyRef={answerScope}
        finalFocus={finalFocus}
      >
        {detail}
      </RequestDrawerFrame>
    );
  }

  return (
    <div
      className={css.page}
      data-phone={phone || undefined}
      data-closed={closedQuestion ? "" : undefined}
      data-phone-bleed={closedQuestion ? "" : undefined}
      data-phone-content-scroll={closedQuestion ? undefined : ""}
    >
      {closedQuestion && (
        <header className={css.closedPhoneHeader} data-phone-header="">
          {back && (
            <IconButton
              icon={ArrowLeft}
              label={
                noAccess ? t("web.focusedRequest.focused.back") : back.label
              }
              render={<a href={back.href} />}
              onClick={(event) => {
                followRouteLink(event, back.href, navigation.onNavigate);
              }}
            />
          )}
          <span>{heading}</span>
        </header>
      )}
      {back && !closedQuestion && (
        <div className={css.pageHeader}>
          <Link
            className={css.backLink}
            href={back.href}
            onClick={(event) => {
              followRouteLink(event, back.href, navigation.onNavigate);
            }}
          >
            <Icon icon={ArrowLeft} size="sm" />
            <span>
              {noAccess ? t("web.focusedRequest.focused.back") : back.label}
            </span>
          </Link>
        </div>
      )}
      <div ref={answerScope} className={css.pageCard}>
        {detail}
      </div>
    </div>
  );
}
