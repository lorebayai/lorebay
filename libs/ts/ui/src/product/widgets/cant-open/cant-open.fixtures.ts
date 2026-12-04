import {
  accessLinks,
  worstAccessLinks,
} from "../../story-data/access-examples";
import type { CantOpenProps } from "./cant-open";

export const storyCantOpenInput = {
  links: accessLinks,
  seeAll: { href: "/files" },
} satisfies Pick<CantOpenProps, "links" | "seeAll">;

export const storyCantOpenInOps = {
  ...storyCantOpenInput,
  spaceId: "research",
  seeAll: { href: "/spaces/research/files" },
} satisfies Pick<CantOpenProps, "links" | "spaceId" | "seeAll">;

export const storyCantOpenWorstCase = worstAccessLinks;
