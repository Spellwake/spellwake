import unittest
from unittest.mock import patch

from check_public_boundary import check_contents, migration_version_errors


class MigrationVersionTests(unittest.TestCase):
    def test_duplicate_timestamp_with_distinct_names(self):
        first = "20261214150000_metadata.sql"
        second = "20261214150000_viewing.sql"
        errors = migration_version_errors(["migrations/" + first, "migrations/" + second])
        self.assertEqual(len(errors), 1)
        self.assertIn(first, errors[0])
        self.assertIn(second, errors[0])

    def test_separate_versions_are_valid(self):
        self.assertEqual(migration_version_errors([
            "20261214150000_metadata.sql", "20261214151000_viewing.sql"
        ]), [])

    def test_missing_version_is_invalid(self):
        self.assertTrue(migration_version_errors(["metadata.sql"]))


class DiffScopedBenchmarkScanTests(unittest.TestCase):
    def test_unchanged_benchmark_skipped_while_changed_and_non_benchmark_scanned(self):
        leak_prefix = "/" + "Users/"
        fake_files = {
            "tests/domains/rules-engine/benchmarks/a/unchanged.benchmark.json": leak_prefix + "alice/leak",
            "tests/domains/rules-engine/benchmarks/a/changed.benchmark.json": leak_prefix + "bob/leak",
            "crates/engine/src/lib.rs": leak_prefix + "carol/leak",
        }
        with patch("check_public_boundary.read_file_text", side_effect=lambda rel, staged: fake_files[rel]):
            errs = check_contents(
                list(fake_files.keys()),
                staged=False,
                changed_benchmarks_only={"tests/domains/rules-engine/benchmarks/a/changed.benchmark.json"},
            )
            self.assertEqual(len(errs), 2)
            joined = "\n".join(errs)
            self.assertNotIn("unchanged.benchmark.json", joined)
            self.assertIn("changed.benchmark.json", joined)
            self.assertIn("crates/engine/src/lib.rs", joined)
