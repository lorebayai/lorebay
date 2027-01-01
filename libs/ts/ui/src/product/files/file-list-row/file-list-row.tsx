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
import {
  FileThumbnail,
  type FileCoverPreview,
  type FileThumbnailPreview,
} from "../file-thumbnail";
import { InlineOverflow } from "../../../styles/inline-overflow";
import css from "./file-list-row.module.css";
import grid from "../file-upload/file-upload-grid.module.css";

export type FileStatusTone = "checked" | "accepted" | "returned" | "to-review";

export function FileStatus({
  children,
  warning,
  tone,
}: {
  children: string;
  warning?: boolean;
  tone?: FileStatusTone;
}) {
  return (
    <span
      className={css.mark}
      data-mark={tone}
      data-warning={warning || undefined}
    >
      <i aria-hidden="true" />
      {children}
    </span>
  );
}

export interface FileListRowProps {
  id: string;
  variant?: "default" | "upload";
  title: string;
  description: ReactNode;
  reviewAge?: string;
  cover: FileCoverPreview;
  thumbnail?: FileThumbnailPreview;
  mark?: string;
  markTone?: FileStatusTone;
  warning?: boolean;
  phone?: boolean;
  action?: { label: string; icon: LucideIcon; onSelect: () => void };
  secondaryLink?: { label: string; href: string };
  selected?: boolean;
  onOpen?: () => void;
}

export function FileListRow({
  id,
  variant = "default",
  title,
  description,
  reviewAge,
  cover,
  thumbnail,
  mark,
  markTone,
  warning,
  phone,
  action,
  secondaryLink,
  selected,
  onOpen,
}: FileListRowProps) {
  const t = useTranslations();
  const words = useId();
  const facts = useId();
  const menu = useRef<HTMLButtonElement>(null);
  if (variant === "upload") {
    return (
      <li
        className={grid.row}
        data-file-row=""
        data-file={id}
        data-phone={phone || undefined}
        tabIndex={-1}
      >
        {onOpen && (
          <button
            type="button"
            className={grid.open}
            data-open-file={id}
            aria-labelledby={words}
            onClick={onOpen}
          />
        )}
        <span className={grid.thumbnail}>
          <FileThumbnail
            preview={thumbnail ?? { kind: "cover", file: cover }}
            draft={cover.draft}
            fit="wide"
          />
        </span>
        <span className={grid.copy}>
          <bdi className={grid.name} id={words}>
            {title}
          </bdi>
          {description && (
            <span className={grid.description}>{description}</span>
          )}
        </span>
        {action && (
          <IconButton
            className={grid.end}
            icon={action.icon}
            size={phone ? "touch" : "md"}
            label={action.label}
            onClick={action.onSelect}
          />
        )}
      </li>
    );
  }
  const hasMeta = Boolean(reviewAge || mark);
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
  const hasTrailing = hasMeta || Boolean(!secondaryLink && more);
  return (
    <li
      className={css.item}
      data-file={id}
      data-selected={selected || undefined}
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
          aria-current={selected ? "true" : undefined}
          aria-labelledby={hasMeta ? `${words} ${facts}` : words}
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
              preview={thumbnail ?? { kind: "cover", file: cover }}
              draft={cover.draft}
              fit="wide"
            />
          </span>
        ) : (
          <FileThumbnail
            preview={thumbnail ?? { kind: "cover", file: cover }}
            draft={cover.draft}
          />
        )}
        <span className={css.copy} id={words}>
          <InlineOverflow as="span" className={css.title}>
            <strong>{title}</strong>
          </InlineOverflow>
          <InlineOverflow as="span" className={css.description}>
            {description}
          </InlineOverflow>
        </span>
        {hasTrailing && (
          <div className={css.trailing}>
            {hasMeta && (
              <span className={css.meta} id={facts}>
                {reviewAge && <small>{reviewAge}</small>}
                {mark && (
                  <FileStatus warning={Boolean(warning)} tone={markTone}>
                    {mark}
                  </FileStatus>
                )}
              </span>
            )}
            {!secondaryLink && more}
          </div>
        )}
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
