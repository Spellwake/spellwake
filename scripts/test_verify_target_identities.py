"""Negative controls for the private six-seat target check."""

import unittest

from verify_target_identities import verify


class TargetIdentities(unittest.TestCase):
    def fixture(self):
        order = [2, 4, 6, 8, 12, 10]
        views = {n: {} for n in (43, 44, 50)}
        for n, seats in views.items():
            for seat in range(6):
                def handle(i):
                    return f"frame-{n}-seat-{seat}-object-{i}"

                targets = [{"handle": handle(i)} for i in range(1, 13)]
                slot = {"maximum": 6, "targets": targets}
                offer = {"slots": [slot]}
                offer = {"xChoices": [{"x": "6", **offer}]}
                snapshot = {
                    "castOffers": [offer] if n == 43 and seat == 0 else [],
                    "zones": [{"zoneType": "battlefield", "handle": "board"}],
                    "stack": [{"targets": [targets[i - 1] for i in order]}] if n == 44 else [],
                    "visibleObjects": [
                        {
                            "handle": handle(i),
                            "zone": "board",
                            "controllerSeatId": (i - 1) // 2,
                            "tapped": n == 50 and i in order,
                        }
                        for i in range(1, 13)
                    ],
                }
                seats[seat] = {
                    "snapshot": snapshot,
                    "references": [
                        {"handle": handle(i), "location": {"kind": "object", "index": str(i)}}
                        for i in range(1, 13)
                    ],
                }
        return views, order

    def test_one_seat_taps_the_wrong_identical_token(self):
        views, order = self.fixture()
        verify(views, 44, 50, order)
        cards = views[50][5]["snapshot"]["visibleObjects"]
        cards[0]["tapped"], cards[1]["tapped"] = True, False
        with self.assertRaises(AssertionError):
            verify(views, 44, 50, order)

    def test_changed_roster_is_rejected(self):
        views, order = self.fixture()
        views[50][1]["snapshot"]["visibleObjects"].pop()
        with self.assertRaises(AssertionError):
            verify(views, 44, 50, order)

    def test_stack_order_and_missing_seat(self):
        views, order = self.fixture()
        targets = views[44][2]["snapshot"]["stack"][0]["targets"]
        targets.reverse()
        with self.assertRaises(AssertionError):
            verify(views, 44, 50, order)
        targets.reverse()
        del views[43][3]
        with self.assertRaises(AssertionError):
            verify(views, 44, 50, order)
