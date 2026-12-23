"""Mutation tests for the interaction inventory."""
import unittest
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import verify_interaction_pipeline as pipeline


class InteractionPipeline(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.sources = {
            key: (pipeline.ROOT / path).read_text(encoding="utf8")
            for key, path in pipeline.SOURCES.items()
        }

    def test_current_routes(self):
        _, issues = pipeline.audit(self.sources)
        self.assertEqual([], issues)

    def test_missing_path(self):
        for boundary, symbol, owner in [
            ("projection", "RuleFrame::Mutation", "RuleFrame::Mutation"),
            ("translation", "PlayerPromptReply::Targets", "PlayerPromptReply::Targets"),
            ("contract", '"artist-excluding"', "PlayerPromptDomain::ArtistExcluding"),
            ("route", '"cascade-cast"', "PlayerDomain::CascadeCast"),
            ("fallback", "PlayerDomain::LibraryTop", "PlayerDomain::LibraryTop"),
            ("schema", "PlayerPromptDomain::Artist", "PlayerPromptDomain::Artist"),
        ]:
            with self.subTest(boundary=boundary, symbol=symbol):
                files = self.sources.copy()
                files[boundary] = files[boundary].replace(symbol, "omitted")
                _, issues = pipeline.audit(files)
                self.assertIn(f"{owner} missing {boundary}", issues)

    def test_new_native_frame_needs_both_directions(self):
        files = self.sources.copy()
        start = "pub enum RuleFrame {"
        files["frames"] = files["frames"].replace(start, start + "\n    NewDecision,")
        _, issues = pipeline.audit(files)
        self.assertEqual(issues, [
            "RuleFrame::NewDecision missing projection",
            "RuleFrame::NewDecision missing translation",
        ])
