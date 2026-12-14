import unittest

from check_public_boundary import migration_version_errors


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
