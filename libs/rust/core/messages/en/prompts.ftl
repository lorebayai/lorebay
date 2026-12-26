# The sentences lorebay-core words for a person to read through an agent.

request-approved-without-decider = { $request } was approved at { $time }: { $words }
join-prompt-connect-step-claude-code =
    This adds Lorebay's address to your Claude Code settings, for all your folders, and leaves other organizations as they are. This step installs no program. Start a new chat, paste this and press Enter:
    ```bash
    ! { $command }
    ```
    Type /reload-plugins, then /mcp. Choose { $connection }, then Authenticate, and sign in. Then paste the message above.
join-prompt-connect-step-antigravity =
    This replaces any other organization in Lorebay that agy is connected to. This step installs no program. Run it in a terminal:
    ```bash
    { $command }
    ```
    Then start a new conversation in agy and type /mcp. Choose lorebay, then Authenticate, sign in and paste the code back into agy. Then paste the message above.
