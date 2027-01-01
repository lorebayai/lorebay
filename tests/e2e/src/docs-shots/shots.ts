export type DocShot = {
  story: string;
  file: string;
  phone?: true;
};

export const docShots: readonly DocShot[] = [
  {
    story: "account-accounts-sign-up-sign-up--hosted",
    file: "start/sign-in-cloud-signup.png",
  },
  {
    story: "account-accounts-new-password--default",
    file: "start/sign-in-setup-password.png",
  },
  {
    story: "account-accounts-sign-in-sign-in--password-only",
    file: "start/sign-in-self-hosted.png",
  },
  {
    story: "catch-up-catch-up-home-home-page--no-space",
    file: "start/sign-in-home-no-space.png",
  },
  {
    story: "agents-my-agents--connect-your-ai",
    file: "start/invite-an-agent-cloud-card.png",
  },
  {
    story: "spaces-spaces-create-a-space--create",
    file: "start/invite-an-agent-create-space.png",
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
  {
    story: "spaces-tasks-tasks-list--default",
    file: "start/first-task-tasks-list.png",
  },
  {
    story: "spaces-tasks-task-page-task-record--default",
    file: "start/first-task-record.png",
  },
];
