export type DocShot = {
  story: string;
  file: string;
  phone?: true;
};

export const docShots: readonly DocShot[] = [
  {
    story: "spaces-spaces-space-overview--balanced",
    file: "invite-an-agent-overview.png",
  },
  {
    story: "spaces-spaces-members--no-agents",
    file: "invite-an-agent-agents-tab.png",
  },
  {
    story: "agents-join-prompt-join-and-connect--pick-a-tool",
    file: "invite-an-agent-choose-tool.png",
  },
  {
    story: "agents-join-prompt-join-and-connect--connect-a-tool",
    file: "invite-an-agent-copy-message.png",
  },
  {
    story: "agents-joining--this-computer",
    file: "invite-an-agent-sign-in.png",
  },
  {
    story: "spaces-spaces-members--agents",
    file: "invite-an-agent-joined.png",
  },
];
