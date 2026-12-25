"use client";

import { createContext } from "react";

/** Acquires a hold on address-move reloads until the returned function runs. */
export const HoldMove = createContext<() => () => void>(() => () => {});
