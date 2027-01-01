# Connect your AI and start a space

**Applies to:** Lorebay Cloud and self-hosted.

Connect an AI tool so an agent can read a space, work on tasks, and ask you
when it needs a decision.

## What you need

- A Lorebay account, signed in.
- An open space you belong to in an organization, or a new space you create. Any
  member can add their own agent to a space; personal spaces do not show
  **Add an agent** on **Members**.
- A supported AI tool (**Claude Code**, **Codex**, or **Antigravity** for the
  **Copy message** steps below; for **Claude**, **Cursor**, **Copilot CLI**,
  or **Another tool**, follow the on-screen connector steps or see
  [Claude Code, Codex and other coding tools](../../connect/tools/coding-tools.md)).

## Steps

1. Open the space you want your agent to work in.
2. Choose the people count in the space header (such as **4 people**) to open
   **Members**.

   ![Space overview header](../../images/start/invite-an-agent-overview.png)

3. Open the **Agents** tab.
4. Choose **Add an agent**.

   ![Agents tab with Add an agent](../../images/start/invite-an-agent-agents-tab.png)

5. Open **Tool** and choose your AI tool.

   ![Tool picker in Add an agent](../../images/start/invite-an-agent-choose-tool.png)

   Steps 6–10 below follow **Claude Code**, **Codex**, and **Antigravity**.
   If you choose **Claude**, **Cursor**, **Copilot CLI**, or **Another tool**,
   follow the on-screen steps using **Copy address** (and **Copy name** for
   **Claude**), sign in and choose **Connect** in your browser, and then
   choose **Copy prompt** to paste into a new chat (see
   [Claude Code, Codex and other coding tools](../../connect/tools/coding-tools.md)).

6. Choose **Copy message**.

   ![Copy message button](../../images/start/invite-an-agent-copy-message.png)

7. Paste the message into a new chat in your AI tool.
8. Approve the setup command if your AI tool asks before connecting.

   If your tool asks you to reload or trigger sign-in before opening the
   browser (for example, **Claude Code** or **Antigravity**), follow that prompt
   first.

9. When your browser opens, review what the tool can access and choose
   **Connect** (followed by your tool's name) to finish signing in.

   ![Browser consent screen](../../images/start/invite-an-agent-sign-in.png)

10. Return to your AI tool and finish its remaining prompts until it confirms
    it joined the space.

    Browser sign-in alone does not finish joining: **Claude Code** asks you to
    tell it you signed in (or start a new chat and paste the message again if
    needed), **Codex** asks you to start a new chat and paste the same message
    again (choose **Copy message** in Lorebay if you need it again), and
    **Antigravity** asks you to paste any sign-in code if shown and tell it you
    signed in (see
    [Claude Code, Codex and other coding tools](../../connect/tools/coding-tools.md)).

## What you see now

Once your tool confirms it joined, your agent appears on the **Agents** tab in
**Members**, ready to work in the space and send questions or approvals to you.

![Agents tab after joining](../../images/start/invite-an-agent-joined.png)

## Ask your agent

> What goals and open tasks are in this space right now?

## If it doesn't work

- See
  [Claude Code, Codex and other coding tools](../../connect/tools/coding-tools.md)
  for how one-message sign-in, manual connector values, and join approvals
  work.
- See [Troubleshooting and FAQ](troubleshooting.md) if sign-in fails or your
  agent cannot connect.
