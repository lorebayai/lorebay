import type { Meta, StoryObj } from "@storybook/react-vite";
import { ConnectorDiagrams, type ConnectorDiagramCopy } from ".";

const copy = {
  app: "Claude",
  settings: "Settings",
  connectors: "Connectors",
  open: "Add custom connector",
  dialog: "Add custom connector",
  nameLabel: "Name",
  addressLabel: "Remote MCP server URL",
  add: "Add",
  openCaption:
    "Open Settings, then Connectors, and choose Add custom connector.",
  addCaption: "Paste the name and address, then choose Add.",
  openAlt: "Claude's Connectors settings with Add custom connector",
  addAlt: "The Add custom connector dialog with Lorebay's name and address",
  addWithoutAddressAlt: "The Add custom connector dialog with Lorebay's name",
} satisfies ConnectorDiagramCopy;

const meta = {
  title: "Product/Agents/ConnectorDiagrams",
  component: ConnectorDiagrams,
  args: { copy, connectorName: "Lorebay" },
  parameters: { layout: "padded" },
} satisfies Meta<typeof ConnectorDiagrams>;
export default meta;
type Story = StoryObj<typeof meta>;

export const WithAddress: Story = {
  args: { address: "https://lorebay.example.com/mcp/rowanfield" },
};

export const WithoutAddress: Story = {};

export const OnPhone: Story = {
  args: WithAddress.args,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ChatGPT: Story = {
  args: {
    address: "https://lorebay.example.com/mcp/rowanfield",
    copy: {
      app: "ChatGPT",
      connectors: "Plugins",
      open: "+ Add custom MCP server",
      dialog: "Add custom MCP server",
      nameLabel: "Name",
      addressLabel: "Address",
      dialogAddressLabel: "Connection",
      confirm: "I understand and want to continue",
      add: "Create as a plugin",
      openCaption: (
        <>
          <strong>Plugins</strong> → + → <strong>Add custom MCP server</strong>
        </>
      ),
      addCaption: (
        <>
          Enter a name, then paste this address under{" "}
          <strong>Connection</strong> → <strong>Create as a plugin</strong>.
        </>
      ),
      addWithoutAddressCaption: (
        <>
          Enter a name, then paste your Lorebay address under{" "}
          <strong>Connection</strong> → <strong>Create as a plugin</strong>.
        </>
      ),
      note: "Only workspace admins and owners can add and publish it.",
      openAlt:
        "ChatGPT's Plugins settings with Add custom MCP server. Marker 1 is on + Add custom MCP server.",
      addAlt:
        "ChatGPT's Add custom MCP server dialog with Lorebay's name, Connection address, and confirmation box ticked. Marker 2 is on Create as a plugin.",
      addWithoutAddressAlt:
        "ChatGPT's Add custom MCP server dialog with Lorebay's name typed in, Connection empty, and confirmation box ticked. Marker 2 is on Create as a plugin.",
    },
  },
};
