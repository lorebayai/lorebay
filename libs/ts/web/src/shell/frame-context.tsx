"use client";

import { createContext } from "react";
import type { AppFrameProps } from "./app-frame";

export const FrameContext = createContext<
  | {
      frame: Omit<AppFrameProps, "children">;
      path: string;
      scope: "person" | "namespace" | undefined;
    }
  | undefined
>(undefined);
