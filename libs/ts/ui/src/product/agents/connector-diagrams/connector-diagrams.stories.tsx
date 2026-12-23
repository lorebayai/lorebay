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
