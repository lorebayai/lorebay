export type DocShot = {
  story: string;
  file: string;
  phone?: true;
};

export const docShots: readonly DocShot[] = [
  {
    story: "spaces-spaces-space-overview--balanced",
    file: "start/invite-an-agent-overview.png",
  },
  {
    story: "spaces-spaces-members--no-agents",
    file: "start/invite-an-agent-agents-tab.png",
  },
  {
    story: "agents-join-prompt-join-and-connect--pick-a-tool",
    file: "start/invite-an-agent-choose-tool.png",
  },
  {
    story: "agents-join-prompt-join-and-connect--connect-a-tool",
    file: "start/invite-an-agent-copy-message.png",
  },
  {
    story: "agents-joining--this-computer",
    file: "start/invite-an-agent-sign-in.png",
  },
  {
    story: "spaces-spaces-members--agents",
    file: "start/invite-an-agent-joined.png",
  },
];
