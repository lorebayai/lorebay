import type { Surface } from "../api/discovery";
import type { RouteId } from "../routes";

export type Shortcut = {
  id: string;
  keys: readonly string[];
  label: string;
  surface?: Surface;
  route?: RouteId;
};

export const shortcuts: readonly Shortcut[] = [
  { id: "search", keys: ["⌘K", "Ctrl+K"], label: "Open search" },
  {
    id: "inbox",
    keys: ["g", "i"],
    label: "Open the Inbox",
    route: "inbox",
  },
  {
    id: "agents",
    keys: ["g", "a"],
    label: "Open My agents",
    route: "my_agents",
  },
  {
    id: "spaces",
    keys: ["g", "s"],
    label: "Open the space switcher with focus in its list",
  },
  {
    id: "home",
    keys: ["g", "h"],
    label: "Open Home",
    route: "home",
  },
  {
    id: "feed",
    keys: ["g", "f"],
    label: "Open the Feed",
    route: "feed",
  },
  {
    id: "list-focus",
    keys: ["j", "k"],
    label: "Move to the next or the previous item in a list",
  },
  {
    id: "open-item",
    keys: ["Enter"],
    label: "Open the item in focus",
  },
  {
    id: "page-search",
    keys: ["/"],
    label: "Move focus to the page’s search",
  },
  { id: "files", keys: ["↑", "↓"], label: "Step through files" },
  {
    id: "compare",
    keys: ["F"],
    label: "Flip between versions",
    surface: "previews",
  },
  {
    id: "answer",
    keys: ["1–9"],
    label: "Pick an option; Enter sends it",
  },
  { id: "help", keys: ["?"], label: "List these shortcuts" },
  {
    id: "close",
    keys: ["Escape"],
    label: "Close a side panel, a menu or search",
  },
];
