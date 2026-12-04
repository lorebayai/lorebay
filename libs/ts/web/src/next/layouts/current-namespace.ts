"use client";

import { createContext } from "react";

export const UnavailablePage = createContext<
  ((path: string) => () => void) | null
>(null);
