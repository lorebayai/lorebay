import type { ReactNode } from "react";
import type { AppFrameProps } from "../../../shell/app-frame";
import type { RouteNavigation } from "../../../shell/route-navigation";

export type PersonalUpdate = {
  id: string;
  title: string;
  detail: string;
};

export type PersonalLandingState =
  | { state: "loading" }
  | { state: "offline"; onRetry: () => void }
  | { state: "unknown"; backHref?: string }
  | { state: "no-access"; backHref?: string }
  | {
      state: "ready" | "offline-cached";
      updates?: readonly PersonalUpdate[];
      onCreateSpace?: () => void;
      onRetry?: () => void;
    };

export type PersonalLandingProps = PersonalLandingState & {
  navigation: RouteNavigation;
  webBase?: string;
  phone?: boolean;
  location?: "home" | "spaces";
  frame?: Omit<AppFrameProps, "children" | "area">;
  homeEmpty?: ReactNode;
  spacesTabEmpty?: ReactNode;
};
