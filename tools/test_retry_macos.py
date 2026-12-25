"""Check the release retry decision without contacting GitHub."""
import unittest
from unittest.mock import patch

import retry_macos as retry


def run_data():
    return dict(name="Native cross builds", headSha="123abc", status="completed", conclusion="failure",
                jobs=[dict(name="execute (macos-26, binary)", conclusion="cancelled", databaseId=17),
                      dict(name="compile", conclusion="success"), dict(name="check", conclusion="skipped")])


NO_RUNNER = dict(annotation_level="failure", message=retry.NO_RUNNER)


class TestMacRetry(unittest.TestCase):
    def test_explicit_retry_only(self):
        for options in ([], ["--retry"]):
            with patch.object(retry, "read", side_effect=[run_data(), [NO_RUNNER]]) as read, \
                    patch.object(retry.subprocess, "run") as rerun:
                retry.main(["42", *options])
                read.assert_called_with("api", "repos/{owner}/{repo}/check-runs/17/annotations")
                if options:
                    rerun.assert_called_once_with(["gh", "run", "rerun", "42", "--failed"], check=True)
                else:
                    rerun.assert_not_called()

    def test_only_capacity_errors(self):
        run = run_data()
        run["name"] = "Portable builds"
        run["jobs"][0]["name"] = "build (macos-26)"
        notice = dict(annotation_level="notice", message="Long queue")
        failure = dict(annotation_level="failure", message="Test failed")
        for notes in ([], [notice], [failure], [NO_RUNNER, failure], [NO_RUNNER, notice]):
            with patch.object(retry, "read", return_value=notes):
                self.assertEqual(retry.capacity_job(run), 17 if notes == [NO_RUNNER, notice] else None)

    def test_other_failures_are_ineligible(self):
        for change in [dict(name="other"), dict(conclusion="cancelled"), dict(status="in_progress"),
                       dict(jobs=[])]:
            self.assertIsNone(retry.capacity_job(run_data() | change))
        for index, change in [(0, dict(name="execute (windows-2025, binary)")),
                              (0, dict(conclusion="failure")), (1, dict(conclusion="failure"))]:
            run = run_data()
            run["jobs"][index].update(change)
            self.assertIsNone(retry.capacity_job(run))


if __name__ == "__main__":
    unittest.main()
