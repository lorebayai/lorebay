Follow these playbook fragments:

- @../../playbook/topics/testing.md

## Deploy suite conventions

A deployment test qualifies release files and complete installations as a
black box. It runs the executables and deployment tools as their users do,
and must not import a crate or substitute source builds for release files.

- The Python suite lives in `tests/deploy/`. One configuration file selects
  a release or local release directory, TLS inputs and two operation-check
  usernames. The suite generates separate people for each E2E journey.
- Every run creates a fresh environment with a unique prefix and removes
  its containers, networks, volumes, images and paths, including on failure.
  It must not change unrelated host resources or existing credentials.
- Check file integrity, install refusals, HTTPS, caller limits, large-file
  streaming, certificate replacement, persistence and removal. After each
  install, run the E2E journeys against that origin; keep no separate product
  journey. Deployment-specific streaming, restart and revocation checks stay
  in this suite.
- Never print or log credentials or passwords. Clients and browsers must
  trust the supplied authority without disabling certificate verification.
- The deployment task sets `runInCI: false`. Run it with
  `moon run tests/deploy:deploy -- /absolute/path/to/config.json`.
- A pull request that changes `deploy/`, `tests/deploy/` or `tests/common/`
  must run the suite, and the run must pass before the pull request lands.
