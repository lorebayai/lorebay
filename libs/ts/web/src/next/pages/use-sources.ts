"use client";

import { useRouter } from "next/navigation";
import { useEffect, useRef, useState, useTransition } from "react";

type Answer = { address: string; revision: number; value: unknown };

/** A source that has nothing to show: still on its way, or refused. */
export type Unanswered = "loading" | "failed";

async function read(address: string, signal: AbortSignal) {
  try {
    const response = await fetch(address, { signal });
    return {
      status: response.status,
      value: response.ok ? ((await response.json()) as unknown) : undefined,
    };
  } catch {
    return { status: 0, value: undefined };
  }
}

/**
 * Reads each source's address on its own, again when `revision` changes, and keeps
 * the last answer while it rereads. A source no longer named is no longer read.
 * `refresh` rereads the page, which gives a new revision.
 */
export function useSources<Answers>(
  addresses: ReadonlyMap<keyof Answers & string, string>,
  revision: number,
): {
  answers: Partial<Answers>;
  unanswered: Partial<Record<keyof Answers & string, Unanswered>>;
  revisions: Partial<Record<keyof Answers & string, number>>;
  refresh: () => void;
} {
  const router = useRouter();
  const [refreshing, startRefresh] = useTransition();
  const [answered, setAnswered] = useState<Record<string, Answer>>({});
  const reads = useRef(
    new Map<
      string,
      {
        address: string;
        revision: number;
        pending: boolean;
        refused: boolean;
        controller: AbortController;
      }
    >(),
  );
  const askedAt = useRef<number>(undefined);

  function refresh() {
    startRefresh(() => {
      router.refresh();
    });
  }

  // An answer counts only for the address asked now, so a source that left starts over.
  const current = Object.entries(answered).filter(
    ([source, { address }]) =>
      addresses.get(source as keyof Answers & string) === address,
  );
  if (current.length < Object.keys(answered).length)
    setAnswered(Object.fromEntries(current));

  useEffect(() => {
    const started = reads.current;
    return () => {
      for (const { controller } of started.values()) controller.abort();
      started.clear();
    };
  }, []);

  useEffect(() => {
    for (const [source, { controller }] of reads.current)
      if (!addresses.has(source as keyof Answers & string)) {
        controller.abort();
        reads.current.delete(source);
      }
    for (const [source, address] of addresses) {
      const old = reads.current.get(source);
      // A read on its way still answers, so frequent live refreshes can't keep a part loading.
      if (
        old?.address === address &&
        (old.pending || old.revision === revision)
      )
        continue;
      old?.controller.abort();
      const controller = new AbortController();
      const refused = old?.refused ?? false;
      const started = {
        address,
        revision,
        pending: true,
        refused,
        controller,
      };
      reads.current.set(source, started);
      void read(address, controller.signal).then(({ status, value }) => {
        if (controller.signal.aborted) return;
        started.pending = false;
        started.refused = status === 401;
        setAnswered((all) => ({
          ...all,
          [source]: { address, revision, value },
        }));
        // The server's next render leads an ended session to sign-in. A source refused twice
        // running asks no more, so a page that renders anyway is not reread in a loop.
        if (status === 401 && !refused && askedAt.current !== revision) {
          askedAt.current = revision;
          refresh();
        }
      });
    }
  });

  const unanswered: Partial<Record<keyof Answers & string, Unanswered>> = {};
  for (const [source, address] of addresses) {
    const answer = answered[source];
    if (answer?.value === undefined)
      unanswered[source] =
        !refreshing &&
        answer?.address === address &&
        answer.revision === revision
          ? "failed"
          : "loading";
  }
  const answers = Object.fromEntries(
    current.map(([source, { value }]) => [source, value]),
  ) as Partial<Answers>;
  const revisions = Object.fromEntries(
    current.map(([source, { revision: answeredRevision }]) => [
      source,
      answeredRevision,
    ]),
  ) as Partial<Record<keyof Answers & string, number>>;
  return { answers, unanswered, revisions, refresh };
}
