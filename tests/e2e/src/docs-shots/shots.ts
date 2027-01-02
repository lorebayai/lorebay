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
  {
    story: "spaces-spaces-create-a-space--create",
    file: "use/spaces-create.png",
  },
  {
    story: "spaces-spaces-space-settings--access",
    file: "use/spaces-settings-access.png",
  },
  {
    story: "spaces-goals-new-goal-from-the-goals-list--create",
    file: "use/goals-new-goal.png",
  },
  {
    story: "spaces-tasks-task-page-task-record--delivered-verdict",
    file: "use/tasks-review.png",
  },
  {
    story: "spaces-knowledge-landing-page--knowledge-landing-page",
    file: "use/knowledge-landing.png",
  },
  {
    story: "spaces-knowledge-editor--new-entry",
    file: "use/knowledge-new-entry.png",
  },
  {
    story: "spaces-knowledge-personal-context--saved",
    file: "use/knowledge-personal-context.png",
  },
  {
    story: "spaces-files-task-files--add-file-empty",
    file: "use/files-add-file.png",
  },
  {
    story: "spaces-files-file-view-file-record--default",
    file: "use/files-preview.png",
  },
  {
    story: "spaces-files-files-page--files-list",
    file: "use/files-list.png",
  },
  {
    story: "spaces-requests-waiting-on-you-inbox--default",
    file: "use/requests-waiting.png",
  },
  {
    story: "spaces-requests-waiting-on-you-focused-request--approval-page",
    file: "use/requests-approval.png",
  },
  {
    story: "catch-up-catch-up-home-home-page--balanced",
    file: "use/catch-up-home.png",
  },
  {
    story: "catch-up-notifications-inbox--all",
    file: "use/catch-up-inbox-all.png",
  },
  {
    story: "spaces-spaces-members--add-found",
    file: "use/add-people-dialog.png",
  },
  {
    story: "catch-up-notifications-notification-settings--default",
    file: "use/notifications-settings.png",
  },
];
