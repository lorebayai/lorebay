import { createContext, type ReactNode } from "react";
import type { AppFrameProps, SpaceSection } from "./app-frame";

export const FrameContext = createContext<
  | {
      frame: Omit<AppFrameProps, "children">;
      pageBanner?: ReactNode;
      path: string;
      navigate?: (href: string) => void | Promise<void>;
      scope: "person" | "namespace" | undefined;
      lastSpace?: { id: string; section?: SpaceSection };
      leave?: () => () => void;
      setPhoneWorkspaceFooter?: (footer?: ReactNode) => void;
    }
  | undefined
>(undefined);
