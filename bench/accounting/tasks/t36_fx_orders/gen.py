"""Input rows of t36 (the first two are the public examples) and how the reference is called.
An order is [number, side, foreign currency, amount named, currency of the amount named]."""
from decimal import Decimal


def call(m, inp):
    try:
        b = m.price_orders([m.Order(n, s, c, Decimal(a), gc) for n, s, c, a, gc in inp["orders"]],
                           {k: Decimal(v) for k, v in inp["mids"].items()})
    except ValueError:
        return "ERROR"
    return [f"{p.number} {p.rate} {p.foreign} {p.eur} {p.fee}" for p in b.orders] + [str(b.total_fees)]


def batch(mids, *orders):
    return {"mids": dict(mids), "orders": [list(o) for o in orders]}


ROWS = [
 ("public example 1", [], batch({"USD": "1.1000", "GBP": "0.8500"}, (1, "buy", "USD", "1000.00", "USD"), (2, "sell", "GBP", "300.00", "EUR"))),
 ("public example 2", [], batch({"USD": "1.1000"}, (1, "buy", "CHF", "500.00", "CHF"))),
 ("the customer rate is rounded before use: 1.0850 less 1.5% is 1.068725, rate 1.0687 gives EUR 935.72 (the unrounded rate gives 935.69)",
  ["R1", "R3", "R4"], batch({"USD": "1.0850"}, (1, "buy", "USD", "1000.00", "USD"))),
 ("a sell rate exactly on a half: 1.0850 plus 1% is 1.09585, which rounds up to 1.0959 (banker's rounding gives 1.0958)",
  ["R1", "R2", "R3"], batch({"USD": "1.0850"}, (1, "sell", "USD", "2500.00", "USD"))),
 ("a customer selling USD gets the mid rate plus 1% (1.1110), not less 1.5% and not plus 1.5%",
  ["R1", "R4"], batch({"USD": "1.1000"}, (1, "sell", "USD", "5000.00", "USD"))),
 ("EUR amount named on a buy: USD = 4,000.00 x 1.0687 = 4,274.80",
  ["R1", "R4", "R5"], batch({"USD": "1.0850"}, (1, "buy", "USD", "4000.00", "EUR"))),
 ("EUR amount named on a buy of yen: 1,000.00 x 159.9148 = 159,914.8, which is JPY 159,915 (whole yen, not 159,914.80)",
  ["R1", "R3", "R5"], batch({"JPY": "162.35"}, (1, "buy", "JPY", "1000.00", "EUR"))),
 ("yen exactly on a half: 3,750.00 x 159.9148 = 599,680.5, which is JPY 599,681 (banker's rounding gives 599,680)",
  ["R2", "R5"], batch({"JPY": "162.35"}, (1, "buy", "JPY", "3750.00", "EUR"))),
 ("a customer sells JPY 500,000 at 163.9735: EUR 3,049.27, and the margin is far above 5.00",
  ["R1", "R4", "R6"], batch({"JPY": "162.35"}, (1, "sell", "JPY", "500000", "JPY"))),
 ("a margin of exactly 5.00 costs no fee",
  ["R6", "R7"], batch({"USD": "1.0850"}, (1, "buy", "USD", "355.06", "USD"))),
 ("a margin of 4.99 costs a fee of 0.01",
  ["R6", "R7"], batch({"USD": "1.0850"}, (1, "buy", "USD", "354.42", "USD"))),
 ("a small CHF sale: EUR 157.66 against a mid value of 159.24 is a margin of 1.58, so the fee is 3.42 (a top-up, not a flat 5.00)",
  ["R1", "R4", "R6", "R7"], batch({"CHF": "0.9420"}, (1, "sell", "CHF", "150.00", "CHF"))),
 ("EUR amount named on a sale: GBP = 80.00 x 0.8504 = 68.03, margin from the mid value of GBP 68.03",
  ["R1", "R3", "R5", "R6"], batch({"GBP": "0.8420"}, (1, "sell", "GBP", "80.00", "EUR"))),
 ("a missing rate later in the batch rejects the whole batch",
  ["R8"], batch({"USD": "1.0850", "GBP": "0.8420"}, (1, "buy", "USD", "100.00", "USD"), (2, "sell", "JPY", "10000", "JPY"))),
 ("a mixed batch in four currencies: each order priced on its own, fees added up",
  ["R1", "R3", "R4", "R5", "R6", "R7"],
  batch({"USD": "1.0850", "GBP": "0.8420", "CHF": "0.9420", "JPY": "162.35"},
        (11, "buy", "GBP", "250.00", "GBP"), (12, "sell", "JPY", "25000", "JPY"), (13, "buy", "CHF", "2000.00", "EUR"),
        (14, "sell", "USD", "75.50", "USD"), (15, "buy", "JPY", "120.00", "EUR"))),
 ("a large order: buy USD 250,000.00 at 1.0687 is EUR 233,929.07",
  ["R1", "R3", "R4"], batch({"USD": "1.0850"}, (1, "buy", "USD", "250000.00", "USD"))),
]
