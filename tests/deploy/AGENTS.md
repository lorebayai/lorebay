Follow these playbook fragments:

- @../../playbook/topics/testing.md

## Deploy suite conventions

A deployment test qualifies release files and complete installations as a
black box. It runs the executables and deployment tools as their users do,
and must not import a crate or substitute source builds for release files.

- The Python suite lives in `tests/deploy/`. It reads the local release
  output under `target/`, generates its own TLS certificates and users file,
  and runs without configuration.
- Every run creates a fresh environment with a unique prefix, clears
  `target/deploy-results/` at start, and removes its containers, networks,
  volumes, images and paths, including on failure, except failed Playwright
  results saved under `target/deploy-results/`. It must not change unrelated
  host resources or existing credentials.
- Check file integrity, `lorebay-server` setup/resume/restart (`setup_checks`),
  install refusals, HTTPS, caller limits, large-file streaming, certificate
  replacement, persistence and removal. Run the `@lorebay/e2e` journeys against
  Compose and both native installs; deployment-specific streaming and restart
  checks stay in this suite.
- Never print or log credentials or passwords, except that failed Playwright
  results saved under `target/deploy-results/` may hold throwaway one-run
  credentials. Clients must trust the supplied authority without disabling
  certificate verification.
- The deployment task sets `runInCI: false`. Run it with
  `moon run tests/deploy:deploy`.
- A pull request that changes `deploy/` or `tests/deploy/` needs a passing
  `image-smoke.yml` run on its branch, which includes this suite, before it
  lands.
