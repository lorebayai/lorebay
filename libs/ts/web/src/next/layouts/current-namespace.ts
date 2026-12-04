"use client";

import { createContext, useContext, useLayoutEffect } from "react";

export const CurrentNamespace = createContext<
  ((id: string) => (() => void) | undefined) | null
>(null);

export function DrawnNamespace({
  id,
  address,
}: {
  id: string;
  address: string;
}) {
  const draw = useContext(CurrentNamespace);
  useLayoutEffect(() => draw?.(id), [draw, id, address]);
  return null;
}
