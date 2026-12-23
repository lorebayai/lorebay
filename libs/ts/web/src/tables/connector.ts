import type { ConnectorDiagramCopy } from "@lorebay/ui/connector-diagrams";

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

export function readConnectorCopy(tool: string): ConnectorCopy | undefined {
  const key = Object.hasOwn(connectorAliases, tool)
    ? connectorAliases[tool]
    : tool;
  if (!key) return undefined;
  return Object.hasOwn(connectorCopy, key)
    ? connectorCopy[key as ConnectorTool]
    : undefined;
}
