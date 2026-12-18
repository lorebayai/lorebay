"use client";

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
import type { ProvenanceSegment } from "@lorebay/ui/provenance-line";
import { ArrowLeft, X } from "lucide-react";
import { useRef, useState } from "react";
import {
  followRouteLink,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type {
  Decide,
  HeldPick,
  Outcome,
  Receipt,
  Request,
  Settled,
} from "../request";
import { RequestDetail } from "../waiting-on-you/request-detail";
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
  navigation: RouteNavigation;
  phone: boolean;
  offline?: boolean;
  error?: string;
  back?: { href: string; label: string };
  settled?: Settled;
}

const emptySettled: Settled = {};
const noop = () => {};

/** Renders a focused Question or Approval inside either an inline-end drawer or a standalone space page. */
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
  navigation,
  phone,
  offline = false,
  error,
  back,
  settled = emptySettled,
}: FocusedRequestViewProps) {
  const answerScope = useRef<HTMLDivElement>(null);
  const drawerTitle = useRef<HTMLHeadingElement>(null);
  const [viewed, setViewed] = useState<readonly string[]>([]);

  const heading = request.targetRequestId
    ? `${request.targetRequestId} · ${request.kind}`
    : request.kind;

  const detail = (
    <div
      ref={answerScope}
      className={css.drawerBody}
      data-phone={phone || undefined}
    >
      <RequestDetail
        request={request}
        shortcuts
        answerScope={answerScope}
        actor={actor}
        space={space}
        provenance={provenance}
        outcome={outcome}
        receipt={receipt}
        notice={notice}
        held={held}
        onUndo={onUndo}
        onDecision={onDecision}
        isDecisionAllowed={isDecisionAllowed}
        actionsSuspended={actionsSuspended}
        navigation={navigation}
        viewed={viewed}
        onView={(changes) => {
          setViewed((current) => [...new Set([...current, ...changes])]);
        }}
        settled={settled}
        phone={phone}
        offline={offline}
        error={error}
      />
    </div>
  );

  if (variant === "drawer") {
    return (
      <Drawer
        side="end"
        open={open}
        onOpenChange={(next) => {
          if (!next) onClose?.();
        }}
      >
        <DrawerBackdrop />
        <DrawerContent
          className={css.sheet}
          layout={phone ? "contained" : undefined}
          initialFocus={() => drawerTitle.current}
        >
          <header className={css.header} data-phone={phone || undefined}>
            <DrawerTitle
              ref={drawerTitle}
              className={css.title}
              tabIndex={-1}
              inlineActions
            >
              {heading}
            </DrawerTitle>
            <IconButton icon={X} label="Close" onClick={onClose ?? noop} />
          </header>
          {detail}
        </DrawerContent>
      </Drawer>
    );
  }

  return (
    <div className={css.page} data-phone={phone || undefined}>
      {(back || request.targetRequestId) && (
        <div className={css.pageHeader}>
          {back ? (
            <Link
              className={css.backLink}
              href={back.href}
              onClick={(event) => {
                followRouteLink(event, back.href, navigation.onNavigate);
              }}
            >
              <Icon icon={ArrowLeft} size="sm" />
              <span>{back.label}</span>
            </Link>
          ) : (
            <span />
          )}
          {request.targetRequestId && (
            <span className={css.requestKey}>{request.targetRequestId}</span>
          )}
        </div>
      )}
      <div className={css.pageCard}>{detail}</div>
    </div>
  );
}
