from dataclasses import dataclass, field, replace

MAX_LOANS = 2


class Rejected(Exception):
    pass


@dataclass(frozen=True)
class Library:
    available: dict[str, int] = field(default_factory=dict)
    loans: frozenset[tuple[str, str]] = frozenset()


def add_book(library: Library, isbn: str, copies: int) -> Library:
    total = library.available.get(isbn, 0) + copies
    return replace(library, available=library.available | {isbn: total})


def loan(library: Library, member: str, isbn: str) -> Library:
    if isbn not in library.available:
        raise Rejected("unknown_book")
    if (member, isbn) in library.loans:
        raise Rejected("already_borrowed")
    if sum(holder == member for holder, _ in library.loans) >= MAX_LOANS:
        raise Rejected("loan_limit")
    if library.available[isbn] == 0:
        raise Rejected("no_copies")
    return Library(
        library.available | {isbn: library.available[isbn] - 1},
        library.loans | {(member, isbn)},
    )


def give_back(library: Library, member: str, isbn: str) -> Library:
    if (member, isbn) not in library.loans:
        raise Rejected("not_borrowed")
    return Library(
        library.available | {isbn: library.available[isbn] + 1},
        library.loans - {(member, isbn)},
    )
