from dataclasses import dataclass
from datetime import date
from decimal import Decimal

# How the JSON documents write values:
#   an amount of money (`Decimal` below, always EUR) is an object {"amount": "12.50", "currency": "EUR"}
#   a decimal number (a rate, a percentage, square metres) is a string: "2.5"
#   a date is a string "YYYY-MM-DD"
#   a whole number (`int`) is a JSON number without a point: 3


@dataclass
class CostCentre:
    code: str
    headcount: int
    square_metres: Decimal
    pcs: int                      # number of PCs


@dataclass
class Sender:
    cost_centre: str              # a service cost centre
    key: str                      # "headcount", "square_metres" or "pcs"


@dataclass
class CostPosting:
    cost_centre: str
    posting_date: date
    amount: Decimal               # EUR; negative for credits and corrections


@dataclass
class AllocationRunRequest:       # the document that comes in; `senders` are the steps, in order
    run_id: str
    period_from: date
    period_to: date
    cost_centres: list[CostCentre]
    senders: list[Sender]
    postings: list[CostPosting]


@dataclass
class AllocationLine:
    sender: str
    receiver: str
    amount: Decimal               # EUR


@dataclass
class CostCentreResult:
    cost_centre: str
    own_costs: Decimal            # EUR
    received: Decimal             # EUR
    passed_on: Decimal            # EUR
    final_cost: Decimal           # EUR


@dataclass
class AllocationRun:              # the document to return
    run_id: str
    allocations: list[AllocationLine]        # step by step; within a step in the order of the cost centre list
    cost_centres: list[CostCentreResult]     # every cost centre, in the order of the list


def allocate_costs(text: str) -> str:
    """`text` is one JSON document with the fields of `AllocationRunRequest`. Return one JSON document with the
    fields of `AllocationRun`. Raise ValueError to reject the run."""
    ...
