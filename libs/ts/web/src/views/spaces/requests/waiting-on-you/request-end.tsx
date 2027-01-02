"use client";

import { IconButton } from "@lorebay/ui/icon-button";
import { Menu, MenuContent, MenuTrigger } from "@lorebay/ui/menu";
import { Ellipsis } from "lucide-react";
import { useTranslations } from "#translator";
import { RequestPane } from "@lorebay/ui/request-pane";
import { useEffect, useRef, type ReactNode } from "react";
import css from "./request-detail.module.css";

export function RequestEndMenu({ children }: { children: ReactNode }) {
  const t = useTranslations();
  const label = t("web.requests.requestDetail.moreActions");
  return (
    <Menu presentation="sheet">
      <MenuTrigger
        render={<IconButton icon={Ellipsis} size="touch" label={label} />}
      />
      <MenuContent align="end" aria-label={label}>
        {children}
      </MenuContent>
    </Menu>
  );
}

export function RequestEnd({
  title,
  attribution,
  phone,
  closed,
  pageHeading,
  action,
  keepActionVisible,
  hint,
  children,
}: {
  title: ReactNode;
  attribution?: ReactNode;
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
      footer={
        atFoot && (action || hint) ? (
          <div className={css.endFooter}>
            {action}
            {hint}
          </div>
        ) : undefined
      }
    >
      <div className={css.endSummary} role={closed ? undefined : "status"}>
        {attribution}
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
        {!atFoot && hint}
      </div>
    </RequestPane>
  );
}
