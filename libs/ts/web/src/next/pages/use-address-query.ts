"use client";

import { usePathname, useRouter } from "next/navigation";
import { startTransition, useLayoutEffect, useOptimistic, useRef } from "react";

export function useAddressQuery<Q extends object>(
  query: Q,
  toSearch: (query: Q) => URLSearchParams,
): readonly [query: Q, change: (patch: Partial<Q>) => void] {
  const router = useRouter();
  const pathname = usePathname();
  const [shown, showQuery] = useOptimistic(query);
  // Holds the latest query across back-to-back updates in one event.
  const latest = useRef(shown);
  useLayoutEffect(() => {
    latest.current = shown;
  }, [shown]);

  function change(patch: Partial<Q>) {
    const next = { ...latest.current, ...patch };
    const search = toSearch(next).toString();
    if (search === toSearch(latest.current).toString()) return;
    latest.current = next;
    startTransition(() => {
      showQuery(next);
      router.replace(search ? `${pathname}?${search}` : pathname, {
        scroll: false,
      });
    });
  }

  return [shown, change] as const;
}
