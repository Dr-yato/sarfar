from dataclasses import dataclass
from datetime import date
from decimal import Decimal
from enum import Enum

# How the JSON documents write values:
#   an amount of money (`Decimal` marked EUR below) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (here an area) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3
#   a `ShareKey` is the string of its value: "Area"; true and false are JSON's true and false


class ShareKey(Enum):
    AREA = "Area"
    PERSONS = "Persons"


@dataclass
class Cost:
    name: str
    amount: Decimal          # EUR, for the whole year
    key: ShareKey
    capped: bool             # counts towards the cap of a tenant

    def __post_init__(self):
        if not self.amount >= 0:
            raise ValueError("a cost must not be negative")


@dataclass
class Flat:
    flat: str
    area: Decimal            # square metres

    def __post_init__(self):
        if not self.area > 0:
            raise ValueError("an area must be above zero")


@dataclass
class Tenancy:
    number: str
    flat: str
    moved_in: date           # the first day of the tenancy, perhaps in an earlier year
    moved_out: date          # the last day, perhaps in a later year; 9999-12-31 when no end is agreed
    persons: int
    advances: Decimal        # EUR, paid for this year

    def __post_init__(self):
        if not self.moved_in <= self.moved_out:
            raise ValueError("a tenancy must not end before it starts")
        if not self.persons >= 1:
            raise ValueError("a tenancy needs at least one person")
        if not self.advances >= 0:
            raise ValueError("the advances must not be negative")


@dataclass
class Cap:
    tenancy: str             # the number of the tenancy
    yearly: Decimal          # EUR

    def __post_init__(self):
        if not self.yearly >= 0:
            raise ValueError("a cap must not be negative")


@dataclass
class BuildingRequest:       # the document that comes in
    year: int
    flats: list[Flat]
    costs: list[Cost]
    tenancies: list[Tenancy]
    caps: list[Cap]


@dataclass
class Statement:
    tenancy: str
    days: int                # days of the tenancy in the year
    shares: list[Decimal]    # EUR, one for each cost, in the order of `costs`, before the cap
    over_cap: Decimal        # EUR, what the cap takes off, else 0.00
    charged: Decimal         # EUR
    advances: Decimal        # EUR
    balance: Decimal         # EUR, above zero: the tenant pays; below zero: the tenant gets it back


@dataclass
class BuildingStatement:     # the document to return
    statements: list[Statement]   # one for each tenancy, in the order of `tenancies`
    total_costs: Decimal     # EUR
    owner_share: Decimal     # EUR


class CheckFailed(Exception):
    """The result breaks a rule: the program is wrong, not the request."""


def distinct(names: list[str]) -> bool:
    return len(set(names)) == len(names)


def all_known(names: list[str], known: list[str]) -> bool:
    return all(n in known for n in names)


def no_overlap(tenancies: list[Tenancy]) -> bool:
    """No flat has two tenancies on the same day."""
    return not any(a.flat == b.flat and a.moved_in <= b.moved_out and b.moved_in <= a.moved_out
                   for i, a in enumerate(tenancies) for b in tenancies[:i])


def days_of_year(year: int) -> int:
    return (date(year, 12, 31) - date(year, 1, 1)).days + 1


def shares_complete(statements: list[Statement], costs: int) -> bool:
    return all(len(s.shares) == costs for s in statements)


def within_caps(statements: list[Statement], costs: list[Cost], caps: list[Cap]) -> bool:
    """A tenant with a cap pays no more than the yearly cap of the capped costs. Without a cap nothing is taken off."""
    yearly = {c.tenancy: c.yearly for c in caps}
    for s in statements:
        paid = sum(share for share, c in zip(s.shares, costs) if c.capped) - s.over_cap     # of the capped costs
        if s.tenancy in yearly and paid > yearly[s.tenancy]:
            return False
        if paid < 0 or s.tenancy not in yearly and s.over_cap != 0:
            return False
    return True


def check_request(request: BuildingRequest) -> None:
    r = request
    if not 2000 <= r.year <= 2100:
        raise ValueError("the year must be from 2000 to 2100")
    if not (len(r.flats) >= 1 and len(r.costs) >= 1 and len(r.tenancies) >= 1):
        raise ValueError("there must be a flat, a cost and a tenancy")
    if not distinct([f.flat for f in r.flats]):
        raise ValueError("a flat is given twice")
    if not distinct([t.number for t in r.tenancies]):
        raise ValueError("a tenancy is given twice")
    if not distinct([c.tenancy for c in r.caps]):
        raise ValueError("a tenancy has two caps")
    if not all_known([t.flat for t in r.tenancies], [f.flat for f in r.flats]):
        raise ValueError("a tenancy of an unknown flat")
    if not all_known([c.tenancy for c in r.caps], [t.number for t in r.tenancies]):
        raise ValueError("a cap of an unknown tenancy")
    if not all(t.moved_in <= date(r.year, 12, 31) and t.moved_out >= date(r.year, 1, 1) for t in r.tenancies):
        raise ValueError("a tenancy has no day in the year")
    if not no_overlap(r.tenancies):
        raise ValueError("a flat has two tenancies on the same day")


def check_result(request: BuildingRequest, result: BuildingStatement) -> None:
    statements = result.statements
    if not [s.tenancy for s in statements] == [t.number for t in request.tenancies]:
        raise CheckFailed("there must be one statement for each tenancy, in order")
    if not [s.advances for s in statements] == [t.advances for t in request.tenancies]:
        raise CheckFailed("the advances must be those of the request")
    if not all(1 <= s.days <= days_of_year(request.year) for s in statements):
        raise CheckFailed("the days must be days of the year")
    if not shares_complete(statements, len(request.costs)):
        raise CheckFailed("a statement must have one share for each cost")
    if not all(all(share >= 0 for share in s.shares) and s.over_cap >= 0 for s in statements):
        raise CheckFailed("no share and nothing over the cap may be negative")
    if not within_caps(statements, request.costs, request.caps):
        raise CheckFailed("no tenant may pay more than the cap")
    if not all(s.charged == sum(s.shares) - s.over_cap for s in statements):
        raise CheckFailed("the amount charged must be the shares less what is over the cap")
    if not all(s.balance == s.charged - s.advances for s in statements):
        raise CheckFailed("the balance must be the amount charged less the advances")
    if not result.total_costs == sum(c.amount for c in request.costs):
        raise CheckFailed("the total must be the sum of the costs")
    if not sum(s.charged for s in statements) + result.owner_share == result.total_costs:
        raise CheckFailed("tenants and owner must bear the costs exactly")


def read_request(text: str) -> BuildingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    ...


def compute(request: BuildingRequest) -> BuildingStatement:
    """Work out the statements."""
    ...


def write_result(result: BuildingStatement) -> str:
    """Write the result as one JSON document with the fields of `BuildingStatement`."""
    ...


def share_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `BuildingRequest`. Return one JSON document with the
    fields of `BuildingStatement`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
