"use client";

import { useRouter } from "next/navigation";
import { useEffect, useRef, useState } from "react";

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
 */
export function useSources<Answers>(
  addresses: ReadonlyMap<keyof Answers & string, string>,
  revision: number,
): {
  answers: Partial<Answers>;
  unanswered: Partial<Record<keyof Answers & string, Unanswered>>;
} {
  const router = useRouter();
  const [answered, setAnswered] = useState<Record<string, Answer>>({});
  const reads = useRef(
    new Map<
      string,
      {
        address: string;
        revision: number;
        pending: boolean;
        controller: AbortController;
      }
    >(),
  );
  const signedOut = useRef<number>(undefined);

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
      const started = { address, revision, pending: true, controller };
      reads.current.set(source, started);
      void read(address, controller.signal).then(({ status, value }) => {
        if (controller.signal.aborted) return;
        started.pending = false;
        // The server's next render leads an ended session to sign-in; ask for it once.
        if (status === 401 && (signedOut.current ?? revision) === revision) {
          if (signedOut.current === undefined) router.refresh();
          signedOut.current = revision;
          return;
        }
        setAnswered((all) => ({
          ...all,
          [source]: { address, revision, value },
        }));
      });
    }
  });

  const unanswered: Partial<Record<keyof Answers & string, Unanswered>> = {};
  for (const [source, address] of addresses) {
    const answer = answered[source];
    if (answer?.value === undefined)
      unanswered[source] =
        answer?.address === address && answer.revision === revision
          ? "failed"
          : "loading";
  }
  const answers = Object.fromEntries(
    Object.entries(answered).map(([source, { value }]) => [source, value]),
  ) as Partial<Answers>;
  return { answers, unanswered };
}
