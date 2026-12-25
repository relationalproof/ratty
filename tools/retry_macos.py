"""Inspect a completed Ratty workflow and optionally retry a missing macOS runner."""
import argparse
import json
import subprocess


WORKFLOWS = {"Native cross builds": "execute (macos-26,", "Portable builds": "build (macos-26)"}
NO_RUNNER = "The job was not acquired by Runner of type hosted even after multiple attempts"


def read(*args):
    return json.loads(subprocess.check_output(["gh", *args], text=True))


def capacity_job(run):
    """Require a single canceled macOS job and no other failed jobs."""
    prefix = WORKFLOWS.get(run["name"])
    if not prefix or run["status"] != "completed" or run["conclusion"] != "failure":
        return None
    failures = [j for j in run["jobs"] if j["conclusion"] not in ("success", "skipped")]
    if len(failures) != 1:
        return None
    job = failures[0]
    if job["conclusion"] != "cancelled" or not job["name"].startswith(prefix):
        return None
    annotations = read("api", "repos/{owner}/{repo}/check-runs/%d/annotations" % job["databaseId"])
    errors = [a["message"] for a in annotations if a["annotation_level"] == "failure"]
    return job["databaseId"] if errors == [NO_RUNNER] else None


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("run", type=int, help="GitHub Actions run ID in the current repository")
    parser.add_argument("--retry", action="store_true", help="Request one rerun of failed jobs")
    args = parser.parse_args(argv)
    run = read("run", "view", str(args.run), "--json", "name,headSha,jobs,status,conclusion")
    job = capacity_job(run)
    if job is None:
        parser.error("No isolated macOS runner acquisition failure found")
    print(f"Run {args.run} at {run['headSha']} did not acquire a macOS runner for job {job}.")
    if args.retry:
        subprocess.run(["gh", "run", "rerun", str(args.run), "--failed"], check=True)


if __name__ == "__main__":
    main()
