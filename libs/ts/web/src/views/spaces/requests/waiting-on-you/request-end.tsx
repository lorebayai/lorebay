"use client";

import { RequestPane } from "@lorebay/ui/request-pane";
import { useEffect, useRef, type ReactNode } from "react";
import css from "./request-detail.module.css";

export function RequestEnd({
  title,
  phone,
  closed,
  pageHeading,
  action,
  keepActionVisible,
  hint,
  children,
}: {
  title: ReactNode;
  phone: boolean;
  closed?: boolean;
  pageHeading?: boolean;
  action?: ReactNode;
  keepActionVisible?: boolean;
  hint?: ReactNode;
  children?: ReactNode;
}) {
  const Heading = pageHeading ? "h1" : "h2";
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    heading.current?.focus({ preventScroll: true });
  }, [closed]);
  const atFoot = !closed || (phone && keepActionVisible);
  return (
    <RequestPane
      className={css.endPane}
      data-request-end={closed ? "closed" : "outcome"}
      data-phone-end={phone || undefined}
      data-request-resolved
      wideCard
      unified={!phone && !closed}
      footer={atFoot ? action : undefined}
    >
      <div className={css.endSummary} role={closed ? undefined : "status"}>
        <Heading
          ref={heading}
          data-pane-heading
          tabIndex={-1}
          className={css.question}
          dir="auto"
        >
          {title}
        </Heading>
        {children}
        {!atFoot && action}
        {hint}
      </div>
    </RequestPane>
  );
}
