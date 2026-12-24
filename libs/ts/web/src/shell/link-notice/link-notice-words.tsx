import type { Translate } from "@lorebay/ui/messages";
import type { ReactNode } from "react";

/** The notice's button: the thing's space by name, or else the Inbox. */
export function wayOnLabel(t: Translate, space?: string): ReactNode {
  return space === undefined
    ? t("web.shell.linkNotice.openInbox")
    : t.rich("web.shell.linkNotice.open", {
        name: space,
        v: (value) => <bdi>{value}</bdi>,
      });
}

export function unavailableTitle(t: Translate): string {
  return t("web.shell.linkNotice.unavailable");
}
