import type { Translate } from "@lorebay/ui/messages";

export const editedByText = (t: Translate, name?: string) =>
  t("web.shell.knowledge.editedBy", {
    named: name ? "yes" : "no",
    name: name ? `\u2068${name}\u2069` : "",
  });
