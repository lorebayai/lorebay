"use client";

import { useSearchParams } from "next/navigation";
import { useEffect, useRef, useState } from "react";

import {
  knowledgeSearchCharacters,
  knowledgeSearchPage,
  type KnowledgeSearchPage,
} from "../../api/knowledge-search";
import { useAppRefresh } from "../../shell/navigation";
import { useWebSettings } from "../../shell/web-settings";
import type { KnowledgeSearch } from "../../views/spaces/knowledge/library/knowledge-results";

interface Scope {
  base: string;
  reader: string;
  namespaceId: string;
  spaceId: string;
  /** The folder the reader is in; empty for the whole space. */
  folder: readonly string[];
  /** Changes when the page reads Knowledge again, so the results do too. */
  revision: unknown;
  released: boolean;
}

const pageKey = "lorebayKnowledgeSearch";

function cut(text: string) {
  return Array.from(text).slice(0, knowledgeSearchCharacters).join("");
}

function isStateRecord(state: unknown): state is Record<string, unknown> {
  return typeof state === "object" && state !== null;
}

function sameCursors(a: readonly string[], b: readonly string[]) {
  return a.length === b.length && a.every((item, index) => item === b[index]);
}

function readKept(state: unknown) {
  if (!isStateRecord(state)) return undefined;
  const kept = state[pageKey];
  if (!isStateRecord(kept)) return undefined;
  if (typeof kept.reader !== "string" || typeof kept.search !== "string")
    return undefined;
  if (
    !Array.isArray(kept.cursors) ||
    !kept.cursors.every((item): item is string => typeof item === "string")
  )
    return undefined;
  return { reader: kept.reader, search: kept.search, cursors: kept.cursors };
}

function keptCursors(reader: string, search: string): readonly string[] {
  if (typeof window === "undefined") return [];
  const kept = readKept(window.history.state);
  return kept && kept.reader === reader && kept.search === search
    ? kept.cursors
    : [];
}

function keepCursors(
  reader: string,
  search: string,
  cursors: readonly string[],
) {
  const base = isStateRecord(window.history.state) ? window.history.state : {};
  // Spread what is there: Next's own keys and other marks stay on the entry.
  window.history.replaceState(
    { ...base, [pageKey]: { reader, search, cursors } },
    "",
    window.location.href,
  );
}

interface Answer {
  asked: string;
  where: string;
  words: string;
  page: number;
  found?: KnowledgeSearchPage;
}

/** The search typed on the Knowledge page, kept in its address as `?q=`. */
export function useKnowledgeSearch({
  base,
  reader,
  namespaceId,
  spaceId,
  folder,
  revision,
  released,
}: Scope) {
  const addressQuery = useSearchParams().get("q") ?? "";
  const [query, setQuery] = useState(() => cut(addressQuery));
  const [seen, setSeen] = useState(addressQuery);
  // The address changes on its own on Back and from the app's search.
  if (seen !== addressQuery) {
    setSeen(addressQuery);
    setQuery(cut(addressQuery));
  }
  const q = released ? query.trim() : "";
  const where = new URLSearchParams({
    in: "knowledge",
    namespace: namespaceId,
    space: spaceId,
    ...(folder.length && { folder: folder.join("/") }),
  }).toString();
  const search = `${where}&${new URLSearchParams({ q }).toString()}`;
  const [paging, setPaging] = useState({
    reader: "",
    search: "",
    cursors: [] as readonly string[],
  });
  // Another search starts at its first page, also when it returns to earlier words.
  if (paging.reader !== reader || paging.search !== search)
    setPaging({
      reader,
      search,
      cursors: q ? keptCursors(reader, search) : [],
    });
  const cursors =
    paging.reader === reader && paging.search === search ? paging.cursors : [];
  const cursor = cursors.at(-1);
  const asked = cursor
    ? `${search}&${new URLSearchParams({ cursor }).toString()}`
    : search;
  const page = cursors.length + 1;
  const [answer, setAnswer] = useState<Answer>();
  if (!q && answer) setAnswer(undefined);
  const [attempt, setAttempt] = useState(0);
  const refresh = useAppRefresh();
  const refused = useRef<string>(undefined);
  const delayMs = useWebSettings().forms.searchDelayMs;

  useEffect(() => {
    if (!q) return;
    const controller = new AbortController();
    const { signal } = controller;
    async function read() {
      let found: KnowledgeSearchPage | undefined;
      try {
        const response = await fetch(`${base}/web/search?${asked}`, {
          signal,
        });
        // A lost space or an ended session: reading the page again says which.
        if ([401, 404].includes(response.status) && refused.current !== asked) {
          refused.current = asked;
          refresh();
        }
        if (response.status === 200)
          found = knowledgeSearchPage.parse(await response.json());
      } catch {
        if (signal.aborted) return;
      }
      if (!signal.aborted) setAnswer({ asked, where, words: q, page, found });
    }
    const timer = window.setTimeout(() => void read(), delayMs);
    return () => {
      window.clearTimeout(timer);
      controller.abort();
    };
  }, [base, q, asked, where, page, attempt, revision, refresh, delayMs]);

  // Re-save after renders: a router refresh rewrites the history entry without custom keys.
  useEffect(() => {
    if (!q || cursors.length === 0) return;
    const kept = readKept(window.history.state);
    if (
      kept &&
      kept.reader === reader &&
      kept.search === search &&
      sameCursors(kept.cursors, cursors)
    )
      return;
    keepCursors(reader, search, cursors);
  });

  function onQuery(typed: string) {
    const next = cut(typed);
    if (next === query) return;
    setQuery(next);
    const address = new URL(window.location.href);
    if (next.trim()) address.searchParams.set("q", next);
    else address.searchParams.delete("q");
    // Pass null, not history.state, or Next's router never learns the URL.
    window.history.replaceState(null, "", address);
  }

  function results(): KnowledgeSearch | undefined {
    // An earlier query's results in this folder stay until the next ones arrive.
    if (!q || answer?.where !== where) return { state: "loading" };
    const current = answer.asked === asked;
    if (!answer.found)
      return current
        ? {
            state: "failed",
            onRetry: () => {
              setAnswer(undefined);
              setAttempt((count) => count + 1);
            },
          }
        : { state: "loading" };
    const { hits, next } = answer.found;
    // The pager stays while the next answer loads, or focus would leave it.
    const turn = (to: readonly string[]) => () => {
      if (!current) return;
      setPaging({ reader, search, cursors: to });
      keepCursors(reader, search, to);
    };
    return {
      state: "ready",
      words: answer.words,
      hits,
      busy: !current,
      page: answer.page,
      onPrevious: answer.page > 1 ? turn(cursors.slice(0, -1)) : undefined,
      onNext: next ? turn([...cursors, next]) : undefined,
    };
  }

  return { query, onQuery, search: results() };
}
