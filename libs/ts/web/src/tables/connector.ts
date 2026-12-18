import { createElement, Fragment, type ReactNode } from "react";
import type { ConnectorDiagramCopy } from "@lorebay/ui/connector-diagrams";

export const connectorTools = ["claude-app", "chatgpt"] as const;
export type ConnectorTool = (typeof connectorTools)[number];

export type ConnectorCopy = {
  title: string;
  name: string;
  diagrams: ConnectorDiagramCopy;
};

const b = (text: string) => createElement("strong", null, text);
const seq = (...parts: ReactNode[]) => createElement(Fragment, null, ...parts);

export const connectorCopy: Record<ConnectorTool, ConnectorCopy> = {
  "claude-app": {
    title: "Add Lorebay to your Claude workspace",
    name: "Lorebay",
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
  chatgpt: {
    title: "Add Lorebay to your ChatGPT workspace",
    name: "Lorebay",
    diagrams: {
      app: "ChatGPT",
      connectors: "Plugins",
      open: "+ Add custom MCP server",
      dialog: "Add custom MCP server",
      nameLabel: "Name",
      addressLabel: "Address",
      dialogAddressLabel: "Connection",
      confirm: "I understand and want to continue",
      add: "Create as a plugin",
      openCaption: seq(b("Plugins"), " → + → ", b("Add custom MCP server")),
      addCaption: seq(
        "Enter a name, then paste this address under ",
        b("Connection"),
        " → ",
        b("Create as a plugin"),
        ".",
      ),
      addWithoutAddressCaption: seq(
        "Enter a name, then paste your Lorebay address under ",
        b("Connection"),
        " → ",
        b("Create as a plugin"),
        ".",
      ),
      note: "Only workspace admins and owners can add and publish it.",
      openAlt:
        "ChatGPT's Plugins settings, open at Add custom MCP server. Marker 1 is on + Add custom MCP server.",
      addAlt:
        "ChatGPT's Add custom MCP server dialog, with the name Lorebay, Lorebay's address under Connection, and the confirmation box ticked. Marker 2 is on Create as a plugin.",
      addWithoutAddressAlt:
        "ChatGPT's Add custom MCP server dialog, with the name Lorebay typed in, Connection empty, and the confirmation box ticked. Marker 2 is on Create as a plugin.",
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
