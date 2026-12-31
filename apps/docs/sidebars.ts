import type { SidebarsConfig } from "@docusaurus/plugin-content-docs";

const sidebars: SidebarsConfig = {
  start: [
    { type: "doc", id: "start/index", label: "Get started" },
    {
      type: "category",
      label: "Before you begin",
      collapsed: true,
      items: [{ type: "doc", id: "concepts", label: "Words we use" }],
    },
    {
      type: "category",
      label: "Your first hour",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "start/invite-an-agent",
          label: "Connect your AI and start a space",
        },
        {
          type: "doc",
          id: "troubleshooting",
          label: "If something doesn't work",
        },
      ],
    },
  ],
  use: [
    { type: "doc", id: "use/index", label: "Use Lorebay" },
    {
      type: "category",
      label: "Do the work",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "knowledge",
          label: "Keep what your team learns",
        },
        {
          type: "doc",
          id: "files",
          label: "Share files and choose who sees them",
        },
      ],
    },
  ],
  connect: [
    { type: "doc", id: "connect-agents", label: "Connect your AI" },
    {
      type: "category",
      label: "Pick your tool",
      collapsed: true,
      items: [{ type: "doc", id: "antigravity", label: "Antigravity" }],
    },
  ],
  server: [
    { type: "doc", id: "server/index", label: "Run your own server" },
    {
      type: "category",
      label: "Set it up",
      collapsed: true,
      items: [
        { type: "doc", id: "install", label: "Install" },
        { type: "doc", id: "configuration", label: "Change settings" },
        {
          type: "doc",
          id: "people",
          label: "Set up accounts and sign-in",
        },
        { type: "doc", id: "security", label: "Make it secure" },
      ],
    },
    {
      type: "category",
      label: "Keep it running",
      collapsed: true,
      items: [
        { type: "doc", id: "upgrades", label: "Update your server" },
        { type: "doc", id: "backup", label: "Back up and restore" },
        {
          type: "doc",
          id: "operations",
          label: "Check health and fix errors",
        },
      ],
    },
    {
      type: "category",
      label: "Behind the scenes",
      collapsed: true,
      items: [
        { type: "doc", id: "operator", label: "Account commands" },
        { type: "doc", id: "data", label: "What is stored where" },
      ],
    },
  ],
  reference: [
    { type: "doc", id: "reference/index", label: "Reference" },
    {
      type: "category",
      label: "For scripts",
      collapsed: true,
      items: [
        { type: "doc", id: "reference/cli", label: "Command line" },
        { type: "doc", id: "reference/web-api", label: "Web API" },
      ],
    },
    {
      type: "category",
      label: "For agent builders",
      collapsed: true,
      items: [
        { type: "doc", id: "reference/mcp", label: "What agents can do" },
        {
          type: "doc",
          id: "rules",
          label: "Exact rules, codes and errors",
        },
      ],
    },
  ],
};

export default sidebars;
