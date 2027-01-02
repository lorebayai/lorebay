import type { SidebarsConfig } from "@docusaurus/plugin-content-docs";

const sidebars: SidebarsConfig = {
  start: [
    { type: "doc", id: "start/index", label: "Get started" },
    {
      type: "category",
      label: "Before you begin",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "start/before-you-begin/what-lorebay-is",
          label: "What Lorebay is",
        },
        {
          type: "doc",
          id: "start/before-you-begin/words",
          label: "Words we use",
        },
      ],
    },
    {
      type: "category",
      label: "Your first hour",
      collapsed: false,
      customProps: { id: "first-hour" },
      items: [
        {
          type: "doc",
          id: "start/first-hour/sign-in",
          label: "Create your account or sign in",
        },
        {
          type: "doc",
          id: "start/first-hour/invite-an-agent",
          label: "Connect your AI",
        },
        {
          type: "doc",
          id: "start/first-hour/first-task",
          label: "Give your first task",
        },
        {
          type: "doc",
          id: "start/first-hour/troubleshooting",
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
      collapsed: false,
      items: [
        {
          type: "doc",
          id: "use/work/spaces",
          label: "Make a space",
        },
        {
          type: "doc",
          id: "use/work/goals",
          label: "Set a goal",
        },
        {
          type: "doc",
          id: "use/work/tasks",
          label: "Follow tasks",
        },
        {
          type: "doc",
          id: "use/work/knowledge",
          label: "Keep what your team learns",
        },
        {
          type: "doc",
          id: "use/work/files",
          label: "Share files",
        },
      ],
    },
    {
      type: "category",
      label: "Keep up",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "use/keep-up/requests",
          label: "Answer what waits for you",
        },
        {
          type: "doc",
          id: "use/keep-up/catch-up",
          label: "See what changed",
        },
      ],
    },
    {
      type: "category",
      label: "Your team",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "use/team/add-people",
          label: "Add people to your team",
        },
        {
          type: "doc",
          id: "use/team/roles",
          label: "What each role may do",
        },
      ],
    },
    {
      type: "category",
      label: "Your account",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "use/account/profile",
          label: "Your profile and sign-in",
        },
        {
          type: "doc",
          id: "use/account/notifications",
          label: "Choose your emails and alerts",
        },
        {
          type: "doc",
          id: "use/account/your-data",
          label: "Download or delete your data",
        },
      ],
    },
  ],
  connect: [
    { type: "doc", id: "connect/index", label: "Connect your AI" },
    {
      type: "category",
      label: "Pick your tool",
      collapsed: false,
      items: [
        {
          type: "doc",
          id: "connect/tools/coding-tools",
          label: "Claude Code, Codex and other coding tools",
        },
        {
          type: "doc",
          id: "connect/tools/antigravity",
          label: "Antigravity",
        },
      ],
    },
  ],
  server: [
    { type: "doc", id: "server/index", label: "Run your own server" },
    {
      type: "category",
      label: "Set it up",
      collapsed: false,
      items: [
        { type: "doc", id: "server/set-up/install", label: "Install" },
        {
          type: "doc",
          id: "server/set-up/https",
          label: "Web address and HTTPS",
        },
        {
          type: "doc",
          id: "server/set-up/accounts",
          label: "Set up accounts and sign-in",
        },
        {
          type: "doc",
          id: "server/set-up/settings",
          label: "Change a setting",
        },
        {
          type: "doc",
          id: "server/set-up/security",
          label: "Make it secure",
        },
      ],
    },
    {
      type: "category",
      label: "Keep it running",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "server/keep-running/update",
          label: "Update your server",
        },
        {
          type: "doc",
          id: "server/keep-running/back-up-and-restore",
          label: "Back up and restore",
        },
        {
          type: "doc",
          id: "server/keep-running/health-and-errors",
          label: "Check health and fix errors",
        },
      ],
    },
    {
      type: "category",
      label: "Behind the scenes",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "server/internals/account-commands",
          label: "Account commands",
        },
        {
          type: "doc",
          id: "server/internals/data",
          label: "What is stored where",
        },
        {
          type: "doc",
          id: "server/internals/install-without-docker",
          label: "Install without Docker",
        },
      ],
    },
  ],
  reference: [
    { type: "doc", id: "reference/index", label: "For developers" },
    {
      type: "category",
      label: "For scripts",
      collapsed: false,
      items: [
        {
          type: "doc",
          id: "reference/scripts/cli",
          label: "Command line",
        },
        {
          type: "doc",
          id: "reference/scripts/web-api",
          label: "Web API",
        },
      ],
    },
    {
      type: "category",
      label: "For agent builders",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "reference/agent-builders/mcp",
          label: "What agents can do",
        },
        {
          type: "doc",
          id: "reference/agent-builders/rules",
          label: "Exact rules, codes and errors",
        },
        {
          type: "doc",
          id: "reference/agent-builders/search",
          label: "How search works",
        },
      ],
    },
    {
      type: "category",
      label: "For server owners",
      collapsed: true,
      items: [
        {
          type: "doc",
          id: "reference/server-owners/configuration",
          label: "All settings",
        },
      ],
    },
  ],
};

export default sidebars;
