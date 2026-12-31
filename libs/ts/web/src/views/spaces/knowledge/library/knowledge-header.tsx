"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { IconButton } from "@lorebay/ui/icon-button";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@lorebay/ui/menu";
import { SearchField } from "@lorebay/ui/search-field";
import { VisuallyHidden } from "@lorebay/ui/visually-hidden";
import { Ellipsis, Plus } from "lucide-react";
import { useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import type { KnowledgeOrder } from "./model";
import styles from "./knowledge-view.module.css";

export function KnowledgeHeader({
  phone,
  blocked,
  empty,
  canEdit,
  newEntryInPage,
  query,
  onQuery,
  onAction,
  searchable,
  menu,
  onCloseSearch,
}: {
  phone: boolean;
  blocked: boolean;
  empty?: boolean;
  canEdit: boolean;
  newEntryInPage?: boolean;
  query: string;
  onQuery: (query: string) => void;
  onAction: (action: string) => void;
  searchable: boolean;
  menu?: ReactNode;
  onCloseSearch?: () => void;
}) {
  const t = useTranslations();
  const searchRef = useRef<HTMLInputElement>(null);

  const searchOnly = Boolean(onCloseSearch);
  useLayoutEffect(() => {
    if (searchOnly) searchRef.current?.focus({ preventScroll: true });
  }, [searchOnly]);

  return (
    <header
      className={styles.header}
      data-search-only={searchOnly || undefined}
    >
      {phone || empty ? (
        <VisuallyHidden render={<h1 />}>
          {t("web.library.header.title")}
        </VisuallyHidden>
      ) : (
        <h1>{t("web.library.header.title")}</h1>
      )}
      {!blocked && (
        <div className={styles.tools}>
          {searchable && (
            <SearchField
              className={phone ? styles.phoneSearch : styles.search}
              inputRef={searchRef}
              data-section-search=""
              label={t("web.library.header.searchLabel")}
              placeholder={t(
                onCloseSearch || !phone
                  ? "web.library.header.searchPlaceholder"
                  : "web.library.header.findAnAnswer",
              )}
              value={query}
              onValueChange={onQuery}
              onCancel={onCloseSearch}
              onKeyDown={(event) => {
                if (event.key === "Escape" && !event.nativeEvent.isComposing)
                  onCloseSearch?.();
              }}
              variant={phone ? "phone" : "list"}
            />
          )}
          {canEdit && !phone && !newEntryInPage && (
            <Button
              variant="secondary"
              leadingIcon={Plus}
              onClick={() => {
                onAction("/new-entry");
              }}
            >
              {t("web.library.header.newEntry")}
            </Button>
          )}
          {menu}
        </div>
      )}
    </header>
  );
}

export function KnowledgeMenu({
  phone,
  folder,
  onCover,
  canEdit,
  canReview,
  onAction,
  onReview,
  onHealth,
  healthSummary,
  order,
  onOrder,
  activity,
  contextLauncherRef,
  onContext,
  onSearch,
  onNewFolder,
}: {
  phone: boolean;
  folder: boolean;
  onCover: boolean;
  canEdit: boolean;
  canReview: boolean;
  onAction: (action: string) => void;
  onReview: () => void;
  onHealth?: () => void;
  healthSummary?: { show: boolean; count?: number };
  order: KnowledgeOrder;
  onOrder: (order: KnowledgeOrder) => void;
  activity: boolean;
  contextLauncherRef?: RefObject<HTMLButtonElement | null>;
  onContext?: () => void;
  onSearch?: () => void;
  onNewFolder?: () => void;
}) {
  const t = useTranslations();
  const orders: { id: KnowledgeOrder; label: string }[] = [
    { id: "name", label: t("web.library.header.orderName") },
  ];
  if (activity)
    orders.push(
      { id: "recent", label: t("web.library.header.orderRecent") },
      { id: "reads", label: t("web.library.header.orderReads") },
      { id: "attention", label: t("web.library.header.orderAttention") },
    );

  return (
    <Menu presentation={phone ? "sheet" : "auto"}>
      <MenuTrigger
        render={
          <IconButton
            ref={contextLauncherRef}
            className={onCover ? styles.coverIcon : undefined}
            data-folder-menu={onCover || undefined}
            size={phone ? "touch" : "page-action"}
            icon={Ellipsis}
            label={t("web.library.header.moreForKnowledge")}
          />
        }
      />
      <MenuContent>
        {onSearch && (
          <MenuItem onSelect={onSearch}>
            {t("web.library.header.searchLabel")}
          </MenuItem>
        )}
        {onContext && (
          <MenuItem aria-haspopup="dialog" onClick={onContext}>
            {t("web.library.header.personalContext")}
          </MenuItem>
        )}
        {phone && canEdit && (
          <MenuItem
            onClick={() => {
              onAction("/new-entry");
            }}
          >
            {t("web.library.header.newEntry")}
          </MenuItem>
        )}
        {onHealth && healthSummary?.show && (
          <MenuItem onClick={onHealth}>
            {healthSummary.count !== undefined && healthSummary.count > 0
              ? t("web.library.header.needsALook", {
                  count: healthSummary.count,
                })
              : t("web.library.header.needsALookMore")}
          </MenuItem>
        )}
        {folder && orders.length > 1 && (
          <>
            <MenuGroup>
              <MenuGroupLabel>
                {t("web.library.header.orderEntries")}
              </MenuGroupLabel>
              <MenuRadioGroup
                aria-label={t("web.library.header.orderEntries")}
                value={order}
                onValueChange={(value) => {
                  const choice = orders.find(({ id }) => id === value);
                  if (choice) onOrder(choice.id);
                }}
              >
                {orders.map(({ id, label }) => (
                  <MenuRadioItem
                    key={id}
                    value={id}
                    label={label}
                    closeOnSelect
                  >
                    {label}
                  </MenuRadioItem>
                ))}
              </MenuRadioGroup>
            </MenuGroup>
            <MenuSeparator />
          </>
        )}
        {canReview && (
          <MenuItem onClick={onReview}>
            {t("web.library.header.review")}
          </MenuItem>
        )}
        <MenuItem
          onClick={() => {
            onAction("/copy-link");
          }}
        >
          {t("web.library.header.copyLink")}
        </MenuItem>
        {onNewFolder && (
          <MenuItem onClick={onNewFolder}>
            {t("web.library.header.newFolder")}
          </MenuItem>
        )}
      </MenuContent>
    </Menu>
  );
}

export function KnowledgeFolderMenu({
  name,
  onNewFolder,
}: {
  name: string;
  onNewFolder: () => void;
}) {
  const t = useTranslations();
  return (
    <Menu>
      <MenuTrigger
        render={
          <IconButton
            className={styles.coverIcon}
            size="page-action"
            icon={Ellipsis}
            label={t("web.library.header.moreForFolder", { name })}
          />
        }
      />
      <MenuContent>
        <MenuItem onClick={onNewFolder}>
          {t("web.library.header.newFolder")}
        </MenuItem>
      </MenuContent>
    </Menu>
  );
}
