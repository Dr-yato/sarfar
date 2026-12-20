"""Input rows of t12 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal

# Price tables: [last billable unit of the tier (0 = no upper limit), unit price].
API = [[10000, "0.0120"], [50000, "0.0095"], [0, "0.0070"]]   # with 1,000 included units
SMS = [[250, "0.0725"], [1000, "0.0687"], [0, "0.0610"]]      # with 50 included units
DEVICES = [[25, "4.40"], [100, "3.80"], [0, "3.20"]]          # with 5 included units


def call(m, inp):
    plan = m.Plan(inp["kind"], inp["included"], [m.Tier(u, Decimal(p)) for u, p in inp["tiers"]], Decimal(inp["minimum"]))
    v = m.usage_invoice(plan, inp["used"])
    return [str(x) for x in (v.billable_units, v.usage_charge, v.top_up, v.net, v.vat, v.gross)]


def api(kind, used, minimum="25.00"):
    return {"kind": kind, "included": 1000, "tiers": API, "minimum": minimum, "used": used}


def sms(kind, used):
    return {"kind": kind, "included": 50, "tiers": SMS, "minimum": "9.90", "used": used}


def devices(kind, used):
    return {"kind": kind, "included": 5, "tiers": DEVICES, "minimum": "49.00", "used": used}


ROWS = [
 ("public example 1", [], api("graduated", 13500)),
 ("public example 2", [], api("volume", 13500)),
 ("graduated, exactly 25 billable units with a tier 'up to 25': all 25 at the first price",
  ["R2", "R3"], devices("graduated", 30)),
 ("graduated, 101 billable units with limits 25 and 100: 25 + 75 + 1 units at the three prices (the limits are not tier sizes)",
  ["R2", "R3"], devices("graduated", 106)),
 ("volume, exactly 25 billable units with a tier 'up to 25': still the first price",
  ["R2", "R4"], devices("volume", 30)),
 ("volume, 26 billable units: all 26 at the second price, which is less in total than 25 units cost",
  ["R2", "R4"], devices("volume", 31)),
 ("usage below the included units: 0 billable units, and the minimum charge comes in as top-up, with VAT on it",
  ["R1", "R6", "R7"], api("graduated", 640)),
 ("one unit over the included units: 0.0120 rounds to 0.01 and the top-up is 24.99",
  ["R1", "R5", "R6"], api("volume", 1001)),
 ("graduated, 10,500 used with 1,000 included: 9,500 billable units are all in the first tier (the tiers count billable units, not units used)",
  ["R1", "R2", "R3"], api("graduated", 10500)),
 ("volume, 10,400 used with 1,000 included: 9,400 billable units are priced at the first tier's price",
  ["R1", "R2", "R4"], api("volume", 10400)),
 ("graduated, the tiers come to 18.125 + 51.525 + 6.10 = 75.75 exactly (rounding each tier first gives 75.76)",
  ["R3", "R5"], sms("graduated", 1150)),
 ("usage charge of exactly 15.225 rounds to 15.23 (half-even gives 15.22)",
  ["R5"], sms("graduated", 260)),
 ("VAT of exactly 4.845 on a net of 25.50 rounds to 4.85 (half-even gives 4.84)",
  ["R7"], api("graduated", 3125)),
 ("usage charge 29.99 against a minimum of 30.00: top-up 0.01, and VAT is charged on 30.00",
  ["R5", "R6", "R7"], api("graduated", 3499, minimum="30.00")),
 ("graduated across all three tiers: 10,000 + 40,000 + 130,000 units",
  ["R3"], api("graduated", 181000)),
 ("volume in the last tier, which has no upper limit: 180,000 units at 0.0070",
  ["R4"], api("volume", 181000)),
 ("a plan with a single price and no included units: 777 x 0.0349 = 27.1173, so 27.12",
  ["R1", "R4", "R5"], {"kind": "volume", "included": 0, "tiers": [[0, "0.0349"]], "minimum": "19.00", "used": 777}),
 ("VAT is 19% of the rounded net 127.66, so 24.26 (19% of the unrounded 127.657 gives 24.25)",
  ["R5", "R7"], api("graduated", 11806)),
]
