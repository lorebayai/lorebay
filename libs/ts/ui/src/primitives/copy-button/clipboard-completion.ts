import { createContext } from "react";

export const ClipboardCompletion = createContext<
  ((result: "copied" | "failed") => void) | null
>(null);
