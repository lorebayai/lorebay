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
import { Ellipsis, Plus, Search } from "lucide-react";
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
  empty,
  canEdit,
  newEntryInPage,
  canReview,
  query,
  root,
  fixCount,
  onQuery,
  onAction,
  onReview,
  onHealth,
  facts,
  order,
  onOrder,
  activity,
  notice,
  searchable,
  contextLauncherRef,
  onContext,
}: {
  phone: boolean;
  blocked: boolean;
  empty?: boolean;
  canEdit: boolean;
  /** The page shows its own "New entry", so the header leaves its button out. */
  newEntryInPage?: boolean;
  canReview: boolean;
  query: string;
  root: boolean;
  fixCount?: number;
  onQuery: (query: string) => void;
  onAction: (action: string) => void;
  onReview: () => void;
  onHealth?: () => void;
  facts?: ReactNode;
  order: KnowledgeOrder;
  onOrder: (order: KnowledgeOrder) => void;
  activity: boolean;
  notice?: ReactNode;
  searchable: boolean;
  contextLauncherRef: RefObject<HTMLButtonElement | null>;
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
      placeholder={t(
        phone && root
          ? "web.library.header.findAnAnswer"
          : "web.library.header.searchPlaceholder",
      )}
      value={query}
      onValueChange={onQuery}
      variant={phone ? "phone" : "list"}
    />
  );
  const title =
    phone || empty ? (
      <VisuallyHidden render={<h1 />}>
        {t("web.library.header.title")}
      </VisuallyHidden>
    ) : (
      <h1>{t("web.library.header.title")}</h1>
    );

  return (
    <>
      <header className={styles.header} data-notice={notice ? "" : undefined}>
        {notice}
        {title}
        {!blocked && (
          <div className={styles.tools}>
            {searchable && (!phone || root) && (
              <div className={phone ? styles.phoneSearch : styles.search}>
                {search}
              </div>
            )}
            {phone && searchable && !root && (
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
            <Menu presentation={phone ? "sheet" : "auto"}>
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
                {phone && canEdit && !newEntryInPage && (
                  <MenuItem
                    onClick={() => {
                      onAction("/new-entry");
                    }}
                  >
                    {t("web.library.header.newEntry")}
                  </MenuItem>
                )}
                {onHealth && fixCount !== undefined && fixCount > 0 && (
                  <MenuItem onClick={onHealth}>
                    {t("web.library.header.needsALook", { count: fixCount })}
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
          </div>
        )}
      </header>
      {facts}
      {phone && searchable && !root && !blocked && (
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
