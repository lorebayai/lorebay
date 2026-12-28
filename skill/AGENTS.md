Follow these playbook fragments:

- @README.md
- @../playbook/topics/testing.md

## Skill conventions

- `skills/lorebay/SKILL.md` is the skill Lorebay ships, in the Agent Skills
  format that Claude Code and Codex both load. Its front matter holds only
  `name`, which is `lorebay` and matches its directory, and `description`, at
  most 1,024 characters.
- Any further file of the skill lives under `skills/lorebay/` and is linked from
  `SKILL.md` by a relative path.
- The skill installs as the plugin `lorebay`, which this folder is.
  `skill:plugin` checks that the marketplaces
  `../.claude-plugin/marketplace.json` for Claude Code and
  `../.agents/plugins/marketplace.json` for Codex each list only it, that its
  manifests `.claude-plugin/plugin.json` and `.codex-plugin/plugin.json` share
  the same metadata and point `skills` at `["./skills/lorebay",
  "./skills/stop-reminder", "./skills/choose", "./skills/clear-choice",
  "./skills/status", "./skills/unattended-run", "./skills/use"]` (with
  `./skills/lorebay` remaining the agent practices
  skill, each command skill setting `disable-model-invocation: true` with
  `agents/openai.yaml` `allow_implicit_invocation: false`, and all `SKILL.md`
  files staying harness-neutral) and `hooks` at `./hooks/hooks.json` with
  executable scripts, that Claude Code's manifest carries a version shaped
  `<x.y.z>+<UTC yyyymmddhhmm>.<8-hex hash>` beside an `icon.png` and Codex's
  none, that neither carries
  `mcpServers` or `userConfig`, and that no file under `skill/`,
  `.claude-plugin/` or `.agents/` (outside `skill/tests/`) embeds a server URL
  or MCP endpoint path. It also checks that Antigravity's manifest
  `.antigravity-plugin/plugin.json` shares that metadata and those skills and
  has no `hooks`, `mcpServers`, `userConfig` or `version`, and that every
  command in `hooks.json`, which Antigravity reads, names an executable `./`
  file and ends in `antigravity`.
- Never edit that `version` line in a pull request, and if a merge conflicts
  on it, take `main`'s. After a merge,
  `.github/workflows/stamp-skill-plugin.yml` runs
  `bash .moon/check-skill-plugin.sh --stamp` on `main` and pushes the result.
  A release tag goes on the stamp commit or later; the release gate runs
  `--check-version`.
- Every skill sits under `skills/`: `agy` names one by its path from there, so
  a skill outside it gets `..` in its command.
- Plugin files stay out of `skills/lorebay/`.
- The skill's text uses no harness-specific syntax, such as a tool namespace
  or a skill mention, so one copy serves every harness (except naming Claude
  Code's plugin disable command, Codex's plugin removal command, and Codex's
  `/hooks`). It names the
  tools by their bare names, as the server's tool list gives them.
- `SKILL.md` is the home of the agent practices: a change to a practice is a
  change to `SKILL.md`.
- The `description` says the skill applies to every session in which
  Lorebay's MCP server is registered in the harness (as `lorebay`, or as
  `lorebay-` and an org's slug), reachable or not and whatever the first ask,
  so a harness loads it without the person naming Lorebay.
- `SKILL.md` states the content practice first, in its own sentence, then
  the 13 practices in session order. It states every requirement of a
  practice without a backstop, since only the skill enforces those practices.
- `SKILL.md` states each requirement once, in the fewest words that keep it
  exact. It repeats no sentence of its own and no tool description, and
  explains only what an agent needs to act.
