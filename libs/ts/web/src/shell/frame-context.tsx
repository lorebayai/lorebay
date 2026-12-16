"use client";

import { createContext } from "react";
import type { AppFrameProps, SpaceSection } from "./app-frame";

export const FrameContext = createContext<
  | {
      frame: Omit<AppFrameProps, "children">;
      path: string;
      scope: "person" | "namespace" | undefined;
      lastSpace?: { id: string; section?: SpaceSection };
    }
  | undefined
>(undefined);
