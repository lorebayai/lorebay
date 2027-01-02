import type { Translate } from "@lorebay/ui/messages";
import type { ReactNode } from "react";

export type ConnectorDiagramCopy = {
  app: string;
  settings?: string;
  connectors: string;
  open: string;
  dialog: string;
  nameLabel: string;
  addressLabel: string;
  dialogAddressLabel?: string;
  confirm?: string;
  add: string;
  openCaption: ReactNode;
  addCaption: ReactNode;
  addWithoutAddressCaption?: ReactNode;
  note?: ReactNode;
  openAlt: string;
  addAlt: string;
  addWithoutAddressAlt: string;
};

export const connectorTools = ["claude-app"] as const;
export type ConnectorTool = (typeof connectorTools)[number];

export type ConnectorCopy = {
  title: string;
  name: string;
  /** Where a workspace admin adds the address, without its scheme. */
  settings: string;
  diagrams: ConnectorDiagramCopy;
};

export const connectorCopy: Record<ConnectorTool, ConnectorCopy> = {
  "claude-app": {
    title: "Add Lorebay to your Claude workspace",
    name: "Lorebay",
    settings: "claude.ai/admin-settings/connectors",
    diagrams: {
      app: "Claude",
      settings: "Admin settings",
      connectors: "Connectors",
      open: "Add custom",
      dialog: "Add custom connector",
      nameLabel: "Name",
      addressLabel: "Address",
      add: "Add",
      openCaption: "Admin settings › Connectors › Add custom",
      addCaption: "Paste the name and address, then Add",
      openAlt:
        "Claude's Admin settings, open at Connectors. Marker 1 is on Add custom.",
      addAlt:
        "Claude's Add custom connector dialog, with the name Lorebay and Lorebay's address typed in. Marker 2 is on Add.",
      addWithoutAddressAlt:
        "Claude's Add custom connector dialog, with the name Lorebay typed in and the address field empty. Marker 2 is on Add.",
    },
  },
};

const connectorAliases: Readonly<Record<string, ConnectorTool>> = {
  claude: "claude-app",
};

function localizedConnectorCopy(
  tool: ConnectorTool,
  t: Translate,
): ConnectorCopy {
  const brand = t("brand");
  return {
    title: t("web.agentPages.connector.claudeTitle", { brand }),
    name: brand,
    settings: connectorCopy[tool].settings,
    diagrams: {
      app: t("web.agentPages.connector.claudeApp"),
      settings: t("web.agentPages.connector.claudeSettings"),
      connectors: t("web.agentPages.connector.claudeConnectors"),
      open: t("web.agentPages.connector.claudeOpen"),
      dialog: t("web.agentPages.connector.claudeDialog"),
      nameLabel: t("web.agentPages.connector.claudeNameLabel"),
      addressLabel: t("web.agentPages.connector.claudeAddressLabel"),
      add: t("web.agentPages.connector.claudeAdd"),
      openCaption: t("web.agentPages.connector.claudeOpenCaption"),
      addCaption: t("web.agentPages.connector.claudeAddCaption"),
      openAlt: t("web.agentPages.connector.claudeOpenAlt"),
      addAlt: t("web.agentPages.connector.claudeAddAlt", { brand }),
      addWithoutAddressAlt: t(
        "web.agentPages.connector.claudeAddWithoutAddressAlt",
        { brand },
      ),
    },
  };
}

export function readConnectorCopy(
  tool: string,
  t?: Translate,
): ConnectorCopy | undefined {
  const key = Object.hasOwn(connectorAliases, tool)
    ? connectorAliases[tool]
    : tool;
  if (!key) return undefined;
  if (!Object.hasOwn(connectorCopy, key)) return undefined;
  const matched = key as ConnectorTool;
  return t ? localizedConnectorCopy(matched, t) : connectorCopy[matched];
}
