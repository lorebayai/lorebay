import type { Translate } from "@lorebay/ui/messages";

export function oauthToolLabel(
  tool: { name: string; reported_name?: string },
  t?: Translate,
) {
  return tool.reported_name && t
    ? t("web.shell.oauthTool.unverified")
    : tool.name;
}

export function reportedToolNameLabel(t: Translate) {
  return t("web.shell.oauthTool.reportedName");
}

export function reportedToolNameDetail(name: string, t: Translate) {
  return t("web.shell.oauthTool.reportedNameDetail", {
    name: `\u2068${name}\u2069`,
  });
}
