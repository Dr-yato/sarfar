import json
import re
from dataclasses import dataclass
from datetime import date
from decimal import Decimal, ROUND_HALF_UP, localcontext
from enum import Enum

CENT = Decimal("0.01")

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


# ---------------------------------------------------------------------------
# Reading helpers

def unique(pairs):               # refuses a key written twice
    d = dict(pairs)
    if len(d) != len(pairs):
        raise ValueError("a key is written twice")
    return d


def fields(v, required, optional=()):      # an object with these keys and no others
    if type(v) is not dict:
        raise ValueError(f"expected an object, found {v!r}")
    for k in v:
        if k not in required and k not in optional:
            raise ValueError(f"unknown field {k}")
    for k in required:
        if k not in v:
            raise ValueError(f"missing field {k}")
    return v


def typed(v, kind):              # `type` and not `isinstance`: True is an int for `isinstance`
    if type(v) is not kind:
        raise ValueError(f"expected {kind.__name__}, found {v!r}")
    return v


def read_decimal(v, places=18):  # a string such as "19.99"; a JSON number is refused
    if not re.fullmatch(r"-?(0|[1-9][0-9]*)(\.[0-9]{1,%d}0*)?" % places, typed(v, str)):
        raise ValueError(f"not a decimal with at most {places} places: {v}")
    return Decimal(v)


def read_eur(v):                 # {"amount": "19.99", "currency": "EUR"}
    fields(v, ("amount", "currency"))
    if v["currency"] != "EUR":
        raise ValueError("expected an amount in EUR")
    return read_decimal(v["amount"], 2)


def read_date(v):                # exactly YYYY-MM-DD
    d = date.fromisoformat(typed(v, str))
    if d.isoformat() != v:
        raise ValueError(f"not YYYY-MM-DD: {v}")
    return d


def read_flat(v):
    fields(v, ("flat", "area"))
    return Flat(typed(v["flat"], str), read_decimal(v["area"]))


def read_cost(v):
    fields(v, ("name", "amount", "key", "capped"))
    return Cost(typed(v["name"], str), read_eur(v["amount"]),
                ShareKey(typed(v["key"], str)), typed(v["capped"], bool))


def read_tenancy(v):
    fields(v, ("number", "flat", "moved_in", "moved_out", "persons", "advances"))
    return Tenancy(typed(v["number"], str), typed(v["flat"], str),
                   read_date(v["moved_in"]), read_date(v["moved_out"]),
                   typed(v["persons"], int), read_eur(v["advances"]))


def read_cap(v):
    fields(v, ("tenancy", "yearly"))
    return Cap(typed(v["tenancy"], str), read_eur(v["yearly"]))


def eur_text(d: Decimal) -> dict:
    # adding Decimal(0) turns a negative zero into a positive zero
    return {"amount": str(d.quantize(CENT) + Decimal(0)), "currency": "EUR"}


# ---------------------------------------------------------------------------

def read_request(text: str) -> BuildingRequest:
    """Read the JSON document. Raise ValueError for anything the ticket says must be refused."""
    doc = fields(json.loads(text, object_pairs_hook=unique, parse_float=Decimal),
                 ("year", "flats", "costs", "tenancies", "caps"))
    year = typed(doc["year"], int)
    flats = [read_flat(v) for v in typed(doc["flats"], list)]
    costs = [read_cost(v) for v in typed(doc["costs"], list)]
    tenancies = [read_tenancy(v) for v in typed(doc["tenancies"], list)]
    caps = [read_cap(v) for v in typed(doc["caps"], list)]
    return BuildingRequest(year=year, flats=flats, costs=costs, tenancies=tenancies, caps=caps)


def compute(request: BuildingRequest) -> BuildingStatement:
    """Work out the statements."""
    with localcontext() as ctx:
        ctx.prec = 120
        year = request.year
        first, last = date(year, 1, 1), date(year, 12, 31)
        total_days = days_of_year(year)

        area = {f.flat: f.area for f in request.flats}
        total_area = sum((f.area for f in request.flats), Decimal(0))
        caps = {c.tenancy: c.yearly for c in request.caps}

        # days of each tenancy within the year, both ends included
        days = []
        for t in request.tenancies:
            start = max(t.moved_in, first)
            end = min(t.moved_out, last)
            days.append((end - start).days + 1)

        # persons times days, over all tenancies of the year
        total_person_days = sum(t.persons * d for t, d in zip(request.tenancies, days))
        area_days_total = total_area * total_days

        statements = []
        for t, d in zip(request.tenancies, days):
            shares = []
            for c in request.costs:
                if c.key is ShareKey.AREA:
                    exact = c.amount * area[t.flat] * d / area_days_total
                else:
                    exact = c.amount * (t.persons * d) / total_person_days
                shares.append(exact.quantize(CENT, rounding=ROUND_HALF_UP))

            capped_sum = sum((s for s, c in zip(shares, request.costs) if c.capped), Decimal(0))
            over = Decimal("0.00")
            if t.number in caps:
                reduced = (caps[t.number] * d / total_days).quantize(CENT, rounding=ROUND_HALF_UP)
                over = max(capped_sum - reduced, Decimal("0.00"))

            charged = sum(shares, Decimal(0)) - over
            balance = charged - t.advances
            statements.append(Statement(tenancy=t.number, days=d, shares=shares, over_cap=over,
                                        charged=charged, advances=t.advances, balance=balance))

        total = sum((c.amount for c in request.costs), Decimal(0))
        owner = total - sum((s.charged for s in statements), Decimal(0))
        return BuildingStatement(statements=statements, total_costs=total, owner_share=owner)


def write_result(result: BuildingStatement) -> str:
    """Write the result as one JSON document with the fields of `BuildingStatement`."""
    doc = {
        "statements": [
            {
                "tenancy": s.tenancy,
                "days": s.days,
                "shares": [eur_text(x) for x in s.shares],
                "over_cap": eur_text(s.over_cap),
                "charged": eur_text(s.charged),
                "advances": eur_text(s.advances),
                "balance": eur_text(s.balance),
            }
            for s in result.statements
        ],
        "total_costs": eur_text(result.total_costs),
        "owner_share": eur_text(result.owner_share),
    }
    return json.dumps(doc)


def share_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `BuildingRequest`. Return one JSON document with the
    fields of `BuildingStatement`."""
    request = read_request(text)
    check_request(request)
    result = compute(request)
    check_result(request, result)
    return write_result(result)
