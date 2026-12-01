# Completing skill acceptance

Every expectation prints pass or fail. Sessions compare their Lorebay tools
with the server's paginated catalog through a script-agent command and record
the installed skill's path and SHA-256. Successful skill reads or a successful
Claude Skill invocation establish loading; installation alone does not.
Claude's init lists tools; Codex's read-only app-server inventory lists them
without starting a model turn. Transcripts are private and sanitized.

Failed automation retries once with a fresh space and the same turns,
retaining both attempts. A second-attempt success says `pass on rerun`.
Interruption stops without retrying; timeout retains partial events and
retries once. Automation exits 1 on failure or 2 pending the person's verdict.
Read each `transcript.json`, answer every question in `verdict.json` with JSON
`true` or `false`, then run:

```bash
python3 -B tests/skill/verdict.py /path/to/evidence/run-directory
```

The verdict exits 0 only when automation and every answer pass; it preserves
a pass on rerun. Questions cover what state cannot show: plan order, actual
Knowledge use and delegation, intent and complete results. A newcomer using
only `skill/README.md` to install stays entirely by hand, outside this suite.

