import unittest

from build_metadata import development_number, package_version


class BuildMetadataTests(unittest.TestCase):
    def test_reads_the_package_version(self):
        self.assertEqual(package_version('[package]\nversion = "0.1.1"\n'), "0.1.1")

    def test_counts_only_development_runs_for_the_current_version(self):
        versions = {"old": "0.1.0", "new": "0.1.1", "next": "0.2.0"}
        runs = [
            {"run_number": 1, "display_title": "Development build", "head_sha": "old"},
            {"run_number": 2, "display_title": "Release build", "head_sha": "new"},
            {"run_number": 3, "display_title": "Development build", "head_sha": "new"},
            {"run_number": 4, "display_title": "Development build", "head_sha": "new"},
            {"run_number": 5, "display_title": "Development build", "head_sha": "next"},
        ]
        self.assertEqual(development_number(runs, "0.1.1", 3, versions.__getitem__), 1)
        self.assertEqual(development_number(runs, "0.1.1", 4, versions.__getitem__), 2)
        self.assertEqual(development_number(runs, "0.2.0", 5, versions.__getitem__), 1)

    def test_fails_instead_of_silently_assigning_an_unknown_number(self):
        with self.assertRaises(ValueError):
            development_number([], "0.1.1", 1, lambda commit: "0.1.1")


if __name__ == "__main__":
    unittest.main()
