import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP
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


# ---------- reading: every value is taken strictly, anything else is a ValueError ----------

PLAIN = re.compile(r"-?(0|[1-9][0-9]*)(\.[0-9]+)?")
DAY = re.compile(r"[0-9]{4}-[0-9]{2}-[0-9]{2}")
CENT = Decimal("0.01")
ZERO = Decimal("0.00")


def once(pairs):
    seen = {}
    for key, value in pairs:
        if key in seen:
            raise ValueError(f"the key {key} is written twice")
        seen[key] = value
    return seen


def fields(value, *names):
    if not isinstance(value, dict) or set(value) != set(names):
        raise ValueError(f"expected an object with exactly the fields {', '.join(names)}")
    return [value[name] for name in names]


def text_of(value):
    if not isinstance(value, str):
        raise ValueError("expected a string")
    return value


def whole(value):
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError("expected a whole number")
    return value


def flag(value):
    if not isinstance(value, bool):
        raise ValueError("expected true or false")
    return value


def number(value):
    if not isinstance(value, str) or not PLAIN.fullmatch(value):
        raise ValueError("expected a decimal number as a string")
    return Decimal(value)


def euros(value):
    amount, currency = fields(value, "amount", "currency")
    if currency != "EUR":
        raise ValueError("expected an amount in EUR")
    amount = number(amount)
    if amount != amount.quantize(CENT):
        raise ValueError("an amount finer than a cent")
    return amount.quantize(CENT)


def day(value):
    if not isinstance(value, str) or not DAY.fullmatch(value):
        raise ValueError("expected a date YYYY-MM-DD")
    return date.fromisoformat(value)


def items(value, read):
    if not isinstance(value, list):
        raise ValueError("expected a list")
    return [read(v) for v in value]


def cents(value):
    return value.quantize(CENT, rounding=ROUND_HALF_UP)


def eur(value):
    return {"amount": str(value.quantize(CENT)), "currency": "EUR"}


def read_flat(value):
    flat, area = fields(value, "flat", "area")
    return Flat(text_of(flat), number(area))


def read_cost(value):
    name, amount, key, capped = fields(value, "name", "amount", "key", "capped")
    return Cost(text_of(name), euros(amount), ShareKey(text_of(key)), flag(capped))


def read_tenancy(value):
    number_, flat, moved_in, moved_out, persons, advances = fields(
        value, "number", "flat", "moved_in", "moved_out", "persons", "advances")
    return Tenancy(text_of(number_), text_of(flat), day(moved_in), day(moved_out), whole(persons), euros(advances))


def read_cap(value):
    tenancy, yearly = fields(value, "tenancy", "yearly")
    return Cap(text_of(tenancy), euros(yearly))


def read_request(text: str) -> BuildingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = json.loads(text, object_pairs_hook=once)
    year, flats, costs, tenancies, caps = fields(doc, "year", "flats", "costs", "tenancies", "caps")
    return BuildingRequest(whole(year), items(flats, read_flat), items(costs, read_cost),
                           items(tenancies, read_tenancy), items(caps, read_cap))


def compute(request: BuildingRequest) -> BuildingStatement:
    """Work out the statements."""
    first, last = date(request.year, 1, 1), date(request.year, 12, 31)
    year_days = days_of_year(request.year)
    area = {f.flat: f.area for f in request.flats}
    caps = {c.tenancy: c.yearly for c in request.caps}
    days = {t.number: (min(t.moved_out, last) - max(t.moved_in, first)).days + 1 for t in request.tenancies}
    all_area = sum(area.values()) * year_days
    all_persons = sum(t.persons * days[t.number] for t in request.tenancies)
    statements = []
    for t in request.tenancies:
        shares = []
        for c in request.costs:
            if c.key is ShareKey.AREA:
                part, all_parts = area[t.flat] * days[t.number], all_area
            else:
                part, all_parts = t.persons * days[t.number], all_persons
            shares.append(cents(c.amount * part / all_parts))
        over_cap = ZERO
        if t.number in caps:
            cap = cents(caps[t.number] * days[t.number] / year_days)
            capped = sum((s for s, c in zip(shares, request.costs) if c.capped), ZERO)
            over_cap = max(capped - cap, ZERO)
        charged = sum(shares, ZERO) - over_cap
        statements.append(Statement(t.number, days[t.number], shares, over_cap, charged, t.advances, charged - t.advances))
    total = sum((c.amount for c in request.costs), ZERO)
    return BuildingStatement(statements, total, total - sum((s.charged for s in statements), ZERO))


def write_result(result: BuildingStatement) -> str:
    """Write the result as one JSON document with the fields of `BuildingStatement`."""
    return json.dumps({
        "statements": [{"tenancy": s.tenancy, "days": s.days, "shares": [eur(x) for x in s.shares], "over_cap": eur(s.over_cap),
                        "charged": eur(s.charged), "advances": eur(s.advances), "balance": eur(s.balance)} for s in result.statements],
        "total_costs": eur(result.total_costs), "owner_share": eur(result.owner_share)})


def share_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `BuildingRequest`. Return one JSON document with the
    fields of `BuildingStatement`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
