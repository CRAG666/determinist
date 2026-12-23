import json
from functools import reduce

from library import Library, Rejected, add_book, give_back, loan

# Same constants as Library.cfg; action names match the spec's.
BOOKS = ("b1", "b2", "b3")
MEMBERS = ("m1", "m2", "m3")
COPIES = 2
ACTIONS = {"Loan": loan, "Return": give_back}


def spec_state(library: Library) -> dict[str, object]:
    return {
        "available": {"#map": sorted(library.available.items())},
        "loans": {"#set": sorted(library.loans)},
    }


start = reduce(lambda library, isbn: add_book(library, isbn, COPIES), BOOKS, Library())
print(json.dumps({"init": spec_state(start)}))
seen = {json.dumps(spec_state(start))}
frontier = [start]
while frontier:
    library = frontier.pop(0)
    for name, action in ACTIONS.items():
        for member in MEMBERS:
            for isbn in BOOKS:
                try:
                    following = action(library, member, isbn)
                except Rejected:
                    continue
                step = {
                    "from": spec_state(library),
                    "action": f"{name}({member},{isbn})",
                }
                print(json.dumps(step | {"to": spec_state(following)}), flush=True)
                if json.dumps(spec_state(following)) not in seen:
                    seen.add(json.dumps(spec_state(following)))
                    frontier.append(following)
