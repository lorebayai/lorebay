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
import { StatusLine } from "@lorebay/ui/status-line";
import {
  Check,
  Ellipsis,
  NotebookText,
  Plus,
  Search,
  TriangleAlert,
} from "lucide-react";
import {
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import type { KnowledgeOrder } from "./model";
import styles from "./knowledge-view.module.css";

export function KnowledgeHeader({
  phone,
  blocked,
  canEdit,
  newEntryInPage,
  canReview,
  query,
  root,
  fixCount,
  places,
  onQuery,
  onAction,
  onReview,
  onHealth,
  facts,
  order,
  onOrder,
  activity,
  spacePageLayout,
  spaceMenu,
  notice,
  searchable,
  contextLauncherRef,
  contextOpen,
  onContext,
}: {
  phone: boolean;
  blocked: boolean;
  canEdit: boolean;
  /** The page shows its own "New entry", so the header leaves its button out. */
  newEntryInPage?: boolean;
  canReview: boolean;
  query: string;
  root: boolean;
  fixCount?: number;
  places: string;
  onQuery: (query: string) => void;
  onAction: (action: string) => void;
  onReview: () => void;
  onHealth?: () => void;
  facts?: ReactNode;
  order: KnowledgeOrder;
  onOrder: (order: KnowledgeOrder) => void;
  activity: boolean;
  spacePageLayout?: boolean;
  spaceMenu?: ReactNode;
  notice?: ReactNode;
  searchable: boolean;
  contextLauncherRef: RefObject<HTMLButtonElement | null>;
  contextOpen: boolean;
  onContext?: () => void;
}) {
  const t = useTranslations();
  const [searchOpen, setSearchOpen] = useState(false);
  const searchId = useId();
  const searchRef = useRef<HTMLDivElement>(null);
  const iconRef = useRef<HTMLButtonElement>(null);
  const focusSearch = useRef(false);
  const showSearch = root || searchOpen || Boolean(query.trim());

  useLayoutEffect(() => {
    if (focusSearch.current) {
      searchRef.current?.querySelector("input")?.focus();
      focusSearch.current = false;
    }
  }, [searchOpen]);

  const orders: { id: KnowledgeOrder; label: string }[] = [
    { id: "name", label: t("web.library.header.orderName") },
  ];
  if (activity)
    orders.push(
      { id: "recent", label: t("web.library.header.orderRecent") },
      { id: "reads", label: t("web.library.header.orderReads") },
      { id: "attention", label: t("web.library.header.orderAttention") },
    );

  const search = (
    <SearchField
      data-section-search=""
      label={t("web.library.header.searchLabel")}
      placeholder={t("web.library.header.searchPlaceholder")}
      value={query}
      onValueChange={onQuery}
      variant={phone ? "phone" : "list"}
    />
  );
  const status = fixCount !== undefined && (
    <StatusLine
      className={styles.status}
      phone={phone}
      tone={fixCount ? "risk" : "on"}
      icon={fixCount ? TriangleAlert : Check}
      word={t("web.library.header.fixCount", { count: fixCount })}
      reason={
        fixCount > 0 && places
          ? t("web.library.header.inPlaces", { places })
          : undefined
      }
      onOpen={onHealth}
    />
  );
  const desktopSpacePage = spacePageLayout && !phone;
  const title = <h1>{t("web.library.header.title")}</h1>;

  return (
    <>
      <header className={styles.header} data-notice={notice ? "" : undefined}>
        {notice}
        {desktopSpacePage && status ? (
          <div className={styles.headerTitle}>
            {title}
            {status}
          </div>
        ) : (
          title
        )}
        {!blocked && (
          <div className={styles.tools}>
            {searchable && !phone && (
              <div className={styles.search}>{search}</div>
            )}
            {phone && searchable && (
              <IconButton
                ref={iconRef}
                className={styles.iconTool}
                data-section-search=""
                label={t("web.library.header.searchLabel")}
                icon={Search}
                aria-expanded={showSearch}
                aria-controls={searchId}
                onClick={() => {
                  if (showSearch)
                    searchRef.current?.querySelector("input")?.focus();
                  else {
                    focusSearch.current = true;
                    setSearchOpen(true);
                  }
                }}
              />
            )}
            {canEdit && !newEntryInPage && (
              <IconButton
                className={styles.iconTool}
                icon={Plus}
                label={t("web.library.header.newEntry")}
                onClick={() => {
                  onAction("/new-entry");
                }}
              />
            )}
            {onContext && !phone && (
              <Button
                ref={contextLauncherRef}
                leadingIcon={NotebookText}
                aria-haspopup="dialog"
                aria-expanded={contextOpen}
                onClick={onContext}
              >
                {t("web.library.header.personalContext")}
              </Button>
            )}
            {phone && !spaceMenu && (
              <Menu presentation="sheet">
                <MenuTrigger
                  render={
                    <IconButton
                      ref={contextLauncherRef}
                      className={styles.iconTool}
                      icon={Ellipsis}
                      label={t("web.library.header.moreForKnowledge")}
                    />
                  }
                />
                <MenuContent>
                  {onContext && (
                    <MenuItem aria-haspopup="dialog" onClick={onContext}>
                      {t("web.library.header.personalContext")}
                    </MenuItem>
                  )}
                  {!root && orders.length > 1 && (
                    <>
                      <MenuGroup>
                        <MenuGroupLabel>
                          {t("web.library.header.orderEntries")}
                        </MenuGroupLabel>
                        <MenuRadioGroup
                          aria-label={t("web.library.header.orderEntries")}
                          value={order}
                          onValueChange={(value) => {
                            const choice = orders.find(
                              ({ id }) => id === value,
                            );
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
                  {canEdit && (
                    <MenuItem
                      onClick={() => {
                        onAction("/new-folder");
                      }}
                    >
                      {t("web.library.header.newFolder")}
                    </MenuItem>
                  )}
                </MenuContent>
              </Menu>
            )}
            {spaceMenu}
          </div>
        )}
        {!desktopSpacePage && status}
      </header>
      {facts}
      {phone && searchable && !blocked && (
        <div
          id={searchId}
          ref={searchRef}
          hidden={!showSearch}
          onKeyDown={(event) => {
            if (event.key !== "Escape") return;
            onQuery("");
            setSearchOpen(false);
            iconRef.current?.focus();
          }}
        >
          {search}
        </div>
      )}
    </>
  );
}
