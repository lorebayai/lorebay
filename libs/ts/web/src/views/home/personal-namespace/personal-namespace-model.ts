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
  /** Stands in place of the offer to create a space. */
  emptyCard?: ReactNode;
  firstSteps?: ReactNode;
  /** The Host's banner, such as a waiting invitation, above the page's content. */
  inboxBanner?: ReactNode;
  /** Whether a banner is currently open (distinct while a dismissed banner finishes collapsing). */
  hasBanner?: boolean;
  homeEmpty?: ReactNode;
  spacesTabEmpty?: ReactNode;
};
