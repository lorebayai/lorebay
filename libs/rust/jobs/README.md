# lorebay-jobs

`lorebay-jobs` holds the `Job` trait every job implements, the job leases
port, `JobLeases`, with its default, and its create migration. `run_job`
runs serial rounds at a positive interval, starting after one interval and
skipping missed ticks. Shutdown lets the active round finish; dropping the
runner cancels it.

## Usage

Run from the repository root:

```bash
moon run libs/rust/jobs:format libs/rust/jobs:lint libs/rust/jobs:build
```
