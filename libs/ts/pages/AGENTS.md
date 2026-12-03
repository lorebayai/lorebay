## Pages conventions

- `@lorebay/pages` holds plain TypeScript pages. Its `build` task compiles
  them with `tsc` into `out/` beside their HTML, and `lorebay-daemon` embeds
  those files, so Cargo builds of the daemon need that task first.
- Pages read and write data in the browser, through the Web API on the same
  origin with the person's sign-in.
- Code must not read `process.env`. The built files hold no secret and no
  deployment's configuration.
