import type { Translate } from "@lorebay/ui/messages";
import type { Surface } from "../api/discovery";
import type { RouteId } from "../routes";

export type Shortcut = {
  id: string;
  keys: readonly string[];
  label: string;
  surface?: Surface;
  route?: RouteId;
};

export function shortcuts(t: Translate): readonly Shortcut[] {
  return [
    {
      id: "search",
      keys: ["⌘K", "Ctrl+K"],
      label: t("web.shell.shortcuts.search"),
    },
    {
      id: "inbox",
      keys: ["g", "i"],
      label: t("web.shell.shortcuts.inbox"),
      route: "inbox",
    },
    {
      id: "agents",
      keys: ["g", "a"],
      label: t("web.shell.shortcuts.agents"),
      route: "my_agents",
    },
    {
      id: "spaces",
      keys: ["g", "s"],
      label: t("web.shell.shortcuts.spaces"),
    },
    {
      id: "home",
      keys: ["g", "h"],
      label: t("web.shell.shortcuts.home"),
      route: "home",
    },
    {
      id: "feed",
      keys: ["g", "f"],
      label: t("web.shell.shortcuts.feed"),
      route: "feed",
    },
    {
      id: "list-focus",
      keys: ["j", "k"],
      label: t("web.shell.shortcuts.listFocus"),
    },
    {
      id: "open-item",
      keys: ["Enter"],
      label: t("web.shell.shortcuts.openItem"),
    },
    {
      id: "page-search",
      keys: ["/"],
      label: t("web.shell.shortcuts.pageSearch"),
    },
    { id: "files", keys: ["↑", "↓"], label: t("web.shell.shortcuts.files") },
    {
      id: "compare",
      keys: ["F"],
      label: t("web.shell.shortcuts.compare"),
      surface: "previews",
    },
    {
      id: "answer",
      keys: ["1–9"],
      label: t("web.shell.shortcuts.answer"),
    },
    { id: "help", keys: ["?"], label: t("web.shell.shortcuts.help") },
    {
      id: "close",
      keys: ["Escape"],
      label: t("web.shell.shortcuts.closePanel"),
    },
  ];
}
