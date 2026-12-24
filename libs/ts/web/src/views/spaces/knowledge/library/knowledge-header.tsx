"use client";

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
    { id: "name", label: "A–Z" },
  ];
  if (activity)
    orders.push(
      { id: "recent", label: "Recently changed" },
      { id: "reads", label: "Most read" },
      { id: "attention", label: "Needs attention" },
    );

  const search = (
    <SearchField
      data-section-search=""
      label="Search Knowledge"
      placeholder="Search"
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
      word={`${String(fixCount)} ${fixCount === 1 ? "entry" : "entries"} to fix`}
      reason={fixCount > 0 && places ? `In ${places}` : undefined}
      onOpen={onHealth}
    />
  );
  const desktopSpacePage = spacePageLayout && !phone;
  const title = <h1>Knowledge</h1>;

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
                label="Search Knowledge"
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
                label="New entry"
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
                Personal context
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
                      label="More for Knowledge"
                    />
                  }
                />
                <MenuContent>
                  {onContext && (
                    <MenuItem aria-haspopup="dialog" onClick={onContext}>
                      Personal context
                    </MenuItem>
                  )}
                  {!root && orders.length > 1 && (
                    <>
                      <MenuGroup>
                        <MenuGroupLabel>Order entries</MenuGroupLabel>
                        <MenuRadioGroup
                          aria-label="Order entries"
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
                  {canReview && <MenuItem onClick={onReview}>Review</MenuItem>}
                  <MenuItem
                    onClick={() => {
                      onAction("/copy-link");
                    }}
                  >
                    Copy link
                  </MenuItem>
                  {canEdit && (
                    <MenuItem
                      onClick={() => {
                        onAction("/new-folder");
                      }}
                    >
                      New folder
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
