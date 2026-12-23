import unittest
from dataclasses import FrozenInstanceError
from functools import reduce

from library import MAX_LOANS, Library, Rejected, add_book, give_back, loan

# Same constants as spec/Library.cfg; TLC reports this many distinct states.
BOOKS = ("b1", "b2", "b3")
MEMBERS = ("m1", "m2", "m3")
COPIES = 2
SPEC_DISTINCT_STATES = 265


def stocked() -> Library:
    return reduce(
        lambda library, isbn: add_book(library, isbn, COPIES), BOOKS, Library()
    )


def reachable_states() -> list[Library]:
    start = stocked()
    seen = {start.loans: start}
    frontier = [start]
    while frontier:
        state = frontier.pop()
        for action in (loan, give_back):
            for member in MEMBERS:
                for isbn in BOOKS:
                    try:
                        following = action(state, member, isbn)
                    except Rejected:
                        continue
                    if following.loans not in seen:
                        seen[following.loans] = following
                        frontier.append(following)
    return list(seen.values())


class SpecConformance(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.states = reachable_states()

    def test_reaches_exactly_the_states_of_the_spec(self):
        self.assertEqual(len(self.states), SPEC_DISTINCT_STATES)

    def test_conservation(self):
        for state in self.states:
            for isbn in BOOKS:
                borrowers = sum(book == isbn for _, book in state.loans)
                self.assertEqual(state.available[isbn] + borrowers, COPIES)

    def test_limit_respected(self):
        for state in self.states:
            for member in MEMBERS:
                held = sum(holder == member for holder, _ in state.loans)
                self.assertLessEqual(held, MAX_LOANS)


class Rejections(unittest.TestCase):
    def assert_rejected(self, reason, action, *args):
        with self.assertRaises(Rejected) as raised:
            action(*args)
        self.assertEqual(str(raised.exception), reason)

    def test_unknown_book(self):
        self.assert_rejected("unknown_book", loan, Library(), "m1", "b1")

    def test_already_borrowed(self):
        library = loan(stocked(), "m1", "b1")
        self.assert_rejected("already_borrowed", loan, library, "m1", "b1")

    def test_loan_limit(self):
        library = loan(loan(stocked(), "m1", "b1"), "m1", "b2")
        self.assert_rejected("loan_limit", loan, library, "m1", "b3")

    def test_no_copies(self):
        library = loan(loan(stocked(), "m1", "b1"), "m2", "b1")
        self.assert_rejected("no_copies", loan, library, "m3", "b1")

    def test_not_borrowed(self):
        self.assert_rejected("not_borrowed", give_back, stocked(), "m1", "b1")


class AddBook(unittest.TestCase):
    def test_adding_an_existing_book_adds_copies(self):
        library = add_book(add_book(Library(), "b1", 2), "b1", 3)
        self.assertEqual(library.available, {"b1": 5})


class Immutable(unittest.TestCase):
    def test_a_library_cannot_be_changed_in_place(self):
        library = stocked()
        with self.assertRaises(FrozenInstanceError):
            setattr(library, "loans", frozenset())  # noqa: B010 – a plain assignment fails the type check
