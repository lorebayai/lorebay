"use client";

import { useTranslations } from "#translator";
import { ChevronRight, Ellipsis, type LucideIcon } from "lucide-react";
import { useId, useRef, type ReactNode } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { IconButton } from "../../../primitives/icon-button";
import {
  Menu,
  MenuContent,
  MenuItem,
  MenuTrigger,
} from "../../../primitives/menu";
import { FileThumbnail, type FileCoverPreview } from "../file-thumbnail";
import { InlineOverflow } from "../../../styles/inline-overflow";
import css from "./file-list-row.module.css";

export function FileStatus({
  children,
  warning,
}: {
  children: string;
  warning?: boolean;
}) {
  return (
    <span
      className={css.mark}
      data-mark={children}
      data-warning={warning || undefined}
    >
      <i aria-hidden="true" />
      {children}
    </span>
  );
}

export interface FileListRowProps {
  id: string;
  title: string;
  description: ReactNode;
  reviewAge?: string;
  cover: FileCoverPreview;
  mark?: string;
  warning?: boolean;
  phone?: boolean;
  action?: { label: string; icon: LucideIcon; onSelect: () => void };
  secondaryLink?: { label: string; href: string };
  onOpen?: () => void;
}

export function FileListRow({
  id,
  title,
  description,
  reviewAge,
  cover,
  mark,
  warning,
  phone,
  action,
  secondaryLink,
  onOpen,
}: FileListRowProps) {
  const t = useTranslations();
  const words = useId();
  const facts = useId();
  const menu = useRef<HTMLButtonElement>(null);
  const more = action && (
    <Menu presentation={phone ? "sheet" : "popover"}>
      <MenuTrigger
        render={
          <IconButton
            className={css.menu}
            icon={Ellipsis}
            label={t("ui.files.fileListRow.moreActions", {
              title: `\u2068${title}\u2069`,
            })}
            ref={menu}
          />
        }
      />
      <MenuContent align="end" variant="compact">
        <MenuItem onSelect={action.onSelect}>
          <Icon icon={action.icon} /> {action.label}
        </MenuItem>
      </MenuContent>
    </Menu>
  );
  return (
    <li
      className={css.item}
      data-file={id}
      data-phone={phone || undefined}
      data-openable={Boolean(onOpen) || undefined}
      data-action={Boolean(action && !secondaryLink) || undefined}
      data-review={Boolean(reviewAge) || undefined}
      data-secondary-link={Boolean(secondaryLink) || undefined}
    >
      {onOpen && (
        <button
          type="button"
          className={css.open}
          data-open-file={id}
          aria-labelledby={`${words} ${facts}`}
          aria-keyshortcuts={action ? "Shift+F10" : undefined}
          onClick={onOpen}
          onKeyDown={(event) => {
            if (!action) return;
            if (
              event.key !== "ContextMenu" &&
              !(event.shiftKey && event.key === "F10")
            )
              return;
            event.preventDefault();
            menu.current?.click();
          }}
        />
      )}
      <div className={css.layout}>
        {reviewAge ? (
          <span className={css.reviewCover}>
            <FileThumbnail
              preview={{ kind: "cover", file: cover }}
              fit="wide"
            />
          </span>
        ) : (
          <FileThumbnail preview={{ kind: "cover", file: cover }} />
        )}
        <span className={css.copy} id={words}>
          <InlineOverflow as="span" className={css.title}>
            <strong>{title}</strong>
          </InlineOverflow>
          <InlineOverflow as="span" className={css.description}>
            {description}
          </InlineOverflow>
        </span>
        <div className={css.trailing}>
          <span className={css.meta} id={facts}>
            {reviewAge && <small>{reviewAge}</small>}
            {mark && <FileStatus warning={Boolean(warning)}>{mark}</FileStatus>}
          </span>
          {!secondaryLink && more}
        </div>
      </div>
      {secondaryLink && (
        <div className={css.actions}>
          <Button
            className={css.secondaryLink}
            variant="ghost"
            size={phone ? "touch" : "sm"}
            trailingIcon={ChevronRight}
            render={<a href={secondaryLink.href} />}
          >
            {secondaryLink.label}
          </Button>
          {more}
        </div>
      )}
    </li>
  );
}
