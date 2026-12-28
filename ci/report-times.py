"""Write each job's minutes to the run's summary and warn about slow jobs and tests."""

import json
import os
import re
from datetime import datetime
from urllib.request import Request, urlopen

JOB_MINUTES = 12
SLOW_TEST = re.compile(r"test (\S+) has been running for over 60 seconds")


def api(path):
    request = Request(f"https://api.github.com/repos/{os.environ['GITHUB_REPOSITORY']}/actions/{path}")
    # A job's log redirects to storage that refuses a second credential.
    request.add_unredirected_header("Authorization", f"Bearer {os.environ['GH_TOKEN']}")
    return urlopen(request, timeout=60).read().decode(errors="replace")


def minutes(job):
    return (datetime.fromisoformat(job["completed_at"]) - datetime.fromisoformat(job["started_at"])).total_seconds() / 60


def main():
    jobs = json.loads(api(f"runs/{os.environ['GITHUB_RUN_ID']}/jobs?per_page=100"))["jobs"]
    ran = [job for job in jobs if job["completed_at"] and job["conclusion"] != "skipped"]
    times = sorted(((minutes(job), job) for job in ran), key=lambda row: row[0], reverse=True)
    with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as summary:
        summary.write("| Job | Minutes |\n| --- | ---: |\n")
        summary.writelines(f"| {job['name']} | {took:.1f} |\n" for took, job in times)
    for took, job in times:
        if took > JOB_MINUTES:
            print(f"::warning::{job['name']} took {took:.1f} minutes")
    for job in (job for job in ran if job["name"].startswith(("unit", "integration"))):
        for test in SLOW_TEST.findall(api(f"jobs/{job['id']}/logs")):
            print(f"::warning::{job['name']}: {test} ran over 60 seconds")


if __name__ == "__main__":
    main()
