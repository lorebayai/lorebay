"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { TrailRow, useColumnPageLabels } from "@lorebay/ui/column";
import { Delayed } from "@lorebay/ui/delayed";
import { OutcomeLine } from "@lorebay/ui/outcome-line";
import {
  Pagination,
  PaginationItem,
  PaginationList,
  PaginationNext,
  PaginationPrevious,
} from "@lorebay/ui/pagination";
import { Skeleton } from "@lorebay/ui/skeleton";
import { useLayoutEffect, useRef } from "react";

import type { KnowledgeSearchHit } from "../../../../api/knowledge-search";
import { PageListState } from "../../../../shell/state-view";
import { trailEntry, type ColumnOptions } from "./knowledge-column";
import { entriesIn, type Folder } from "./model";
import styles from "./knowledge-view.module.css";

export type KnowledgeSearch =
  | { state: "loading" }
  | { state: "failed"; onRetry: () => void }
  | {
      state: "ready";
      words: string;
      hits: readonly KnowledgeSearchHit[];
      /** The hits shown are about to be replaced. */
      busy?: boolean;
      /** From 1. A search's total is unknown while more pages follow. */
      page: number;
      onPrevious?: () => void;
      onNext?: () => void;
    };

const isolate = (value: string) => `\u2068${value}\u2069`;

export interface KnowledgeResultsProps {
  search: KnowledgeSearch;
  root: Folder;
  place: string;
  folder?: boolean;
  limit?: number;
  baseHref: string;
  phone: boolean;
  columnOptions: ColumnOptions;
  onClear: () => void;
  onSearchAll?: () => void;
  onOpen: (hit: KnowledgeSearchHit, href: string, keyboard: boolean) => void;
}

export function KnowledgeResults(props: KnowledgeResultsProps) {
  const t = useTranslations();
  const { search, limit } = props;
  const found = search.state === "ready" ? search : undefined;
  const empty = found && found.hits.length === 0 && found.page === 1;
  return (
    <section
      className={styles.results}
      data-empty={empty || undefined}
      aria-label={t("web.library.view.searchResults")}
    >
      {limit !== undefined && (
        <p className={styles.searchCut}>
          {t("web.library.view.searchCut", { limit })}
        </p>
      )}
      <div
        className={styles.resultBody}
        aria-busy={search.state === "loading" || Boolean(found?.busy)}
      >
        {search.state === "loading" ? (
          <Delayed className={styles.resultsLoading}>
            <Skeleton />
            <Skeleton />
            <Skeleton />
          </Delayed>
        ) : search.state === "failed" ? (
          // A line rather than a picture, which would not load offline.
          <div className={styles.resultHead}>
            <OutcomeLine
              outcome={{ kind: "failed" }}
              onRetry={search.onRetry}
            />
          </div>
        ) : (
          <Found {...props} found={search} />
        )}
      </div>
    </section>
  );
}

function Found({
  found,
  root,
  place,
  folder,
  baseHref,
  phone,
  columnOptions,
  onClear,
  onSearchAll,
  onOpen,
}: KnowledgeResultsProps & {
  found: Extract<KnowledgeSearch, { state: "ready" }>;
}) {
  const t = useTranslations();
  const { hits, page, onPrevious, onNext } = found;
  const list = useRef<HTMLUListElement>(null);
  const turned = useRef(false);
  useLayoutEffect(() => {
    if (!turned.current) return;
    turned.current = false;
    list.current?.scrollIntoView({ block: phone ? "start" : "nearest" });
  }, [page, phone]);
  const entries = new Map(entriesIn(root).map((entry) => [entry.id, entry]));
  if (!hits.length && page === 1) {
    const clearSearch = (
      <Button
        className={styles.resultClear}
        variant="secondary"
        size={phone ? "touch" : "lg"}
        onClick={onClear}
      >
        {t("web.library.view.clearSearch")}
      </Button>
    );
    return (
      <div className={styles.resultEmpty}>
        <PageListState
          pose="not-found"
          title={
            <span role="status">
              {t("web.library.view.noMatchTitle", {
                words: isolate(found.words),
              })}
            </span>
          }
          line={t("web.library.view.noMatchLine")}
          actionContent={
            folder && onSearchAll ? (
              <div className={styles.resultActions}>
                {clearSearch}
                <Button
                  variant="ghost"
                  size={phone ? "touch" : "md"}
                  onClick={onSearchAll}
                >
                  {t("web.library.view.searchAll")}
                </Button>
              </div>
            ) : (
              clearSearch
            )
          }
        />
      </div>
    );
  }
  const paged = page > 1 || onNext !== undefined;
  return (
    <>
      {(folder || !paged) && (
        <div className={styles.resultHead}>
          <p role="status">
            {folder
              ? paged
                ? t.rich("web.library.view.searchingPlace", {
                    place,
                    value: (value) => <bdi>{value}</bdi>,
                  })
                : t.rich("web.library.view.foundInPlace", {
                    count: hits.length,
                    place,
                    value: (value) => <bdi>{value}</bdi>,
                  })
              : t("web.library.view.foundCount", { count: hits.length })}
          </p>
          {folder && onSearchAll && (
            <Button
              variant="ghost"
              size="sm"
              className={styles.searchAll}
              onClick={onSearchAll}
            >
              {t("web.library.view.searchAll")}
            </Button>
          )}
        </div>
      )}
      <ul
        ref={list}
        className={styles.resultRows}
        data-phone={phone || undefined}
        data-list-keys="li"
        data-list-opener="[data-trail-row]"
      >
        {hits.map((hit) => {
          const known = entries.get(hit.id);
          const href = [
            baseHref,
            ...hit.path.split("/").map(encodeURIComponent),
          ].join("/");
          return (
            <li key={hit.id}>
              <TrailRow
                item={{
                  ...(known
                    ? trailEntry(known, columnOptions)
                    : {
                        kind: "entry",
                        id: hit.id,
                        counts: { review: 0, fix: 0, new: 0 },
                      }),
                  name: hit.name,
                }}
                phone={phone}
                href={href}
                note={`${isolate(hit.path)}${hit.text ? ` · ${isolate(hit.text)}` : ""}`}
                onOpen={(keyboard) => {
                  onOpen(hit, href, keyboard);
                }}
              />
            </li>
          );
        })}
      </ul>
      {paged && (
        <Pager
          page={page}
          onPrevious={onPrevious}
          onNext={onNext}
          onTurn={() => {
            turned.current = true;
          }}
        />
      )}
    </>
  );
}

function Pager({
  page,
  onPrevious,
  onNext,
  onTurn,
}: {
  page: number;
  onPrevious?: () => void;
  onNext?: () => void;
  onTurn: () => void;
}) {
  const t = useTranslations();
  const labels = useColumnPageLabels();
  return (
    <Pagination
      className={styles.resultPager}
      aria-label={t("web.library.view.searchResults")}
      labels={labels}
      page={page}
      pageCount={page + Number(onNext !== undefined)}
      onPageChange={(next) => {
        onTurn();
        (next > page ? onNext : onPrevious)?.();
      }}
    >
      {() => (
        <PaginationList>
          <PaginationItem>
            <PaginationPrevious
              label={labels.previous}
              aria-label={labels.previousPage}
            />
          </PaginationItem>
          <li aria-live="polite">{labels.page(String(page))}</li>
          <PaginationItem>
            <PaginationNext label={labels.next} aria-label={labels.nextPage} />
          </PaginationItem>
        </PaginationList>
      )}
    </Pagination>
  );
}
