"""Input rows of t57. Each document is exactly what the solution receives (a str is the text itself).
Expected results come from ref.py; HAND holds results worked out by hand, which parity.py compares with them."""
import json


def eur(s):
    return {"amount": s, "currency": "EUR"}


def contract(start, end, price, changes=(), cancelled=None, number="SC-1042"):
    return {"contract_number": number, "start": start, "end": end, "price": eur(price),
            "changes": [{"effective": e, "added": eur(a), "new_end": n} for e, a, n in changes],
            "cancellation": None if cancelled is None else {"last_day": cancelled[0], "refund_pct": cancelled[1]}}


PUBLIC = [
 ("public example 1", contract("2026-01-01", "2026-03-31", "1000.00")),
 ("public example 2", contract("2026-04-01", "2026-06-30", "910.00", cancelled=("2026-05-10", "50"))),
 ("public example 3", contract("2026-01-01", "2026-12-31", "3650.00", [("2026-12-01", "-400.00", "2026-12-31")])),
]

BUSINESS = [
 ("a change on 1 July adds 920.00: what was earned stays, the rest is spread over the rest of the year (tempting: restated from January)",
  ["R3", "R4"], contract("2026-01-01", "2026-12-31", "3650.00", [("2026-07-01", "920.00", "2026-12-31")])),
 ("a change in the middle of a month that also moves the end: April earns on both terms",
  ["R1", "R2", "R3", "R4"], contract("2026-04-01", "2026-05-31", "610.00", [("2026-04-16", "90.00", "2026-06-14")])),
 ("the same contract cancelled after the change: the refund is a share of what is not earned (tempting: of the price)",
  ["R2", "R3", "R5"], contract("2026-04-01", "2026-05-31", "610.00", [("2026-04-16", "90.00", "2026-06-14")], ("2026-05-20", "40"))),
 ("cancelled in an earlier month than the end: no lines after that month, the fee is not spread",
  ["R5", "R6"], contract("2026-02-15", "2027-02-14", "7300.00", cancelled=("2026-06-15", "25"))),
 ("a first and a last month with one day each",
  ["R1", "R6"], contract("2026-01-31", "2026-05-01", "455.00")),
 ("the change shortens the contract and reduces the price",
  ["R3"], contract("2026-03-01", "2026-12-31", "6120.00", [("2026-08-10", "-1250.50", "2026-10-31")])),
 ("the change prolongs the contract for no more money: the same rest over more days",
  ["R3"], contract("2026-01-01", "2026-06-30", "1810.00", [("2026-04-01", "0.00", "2026-09-30")])),
 ("the last day of service is the last day agreed: everything is earned, no fee, no refund",
  ["R5"], contract("2026-05-10", "2026-08-09", "1234.56", cancelled=("2026-08-09", "80"))),
 ("cancelled on the first day of the contract: that day is still earned (tempting: nothing is earned)",
  ["R1", "R5"], contract("2026-09-01", "2026-09-30", "300.00", cancelled=("2026-09-01", "100"))),
 ("cancelled on the first day of a change: one day at the new terms",
  ["R3", "R5"], contract("2026-09-01", "2026-11-30", "910.00", [("2026-10-01", "305.00", "2026-11-30")], ("2026-10-01", "50"))),
 ("a change takes away exactly what is left: the remaining days earn 0.00 and the months are still listed",
  ["R3", "R6"], contract("2026-01-01", "2026-03-31", "900.00", [("2026-02-01", "-590.00", "2026-03-31")])),
 ("a change takes away one cent more than what is left: refused",
  ["R7"], contract("2026-01-01", "2026-03-31", "900.00", [("2026-02-01", "-590.01", "2026-03-31")])),
 ("a reduction far below the price, and yet more than what is left in October: refused (tempting: compared with the price)",
  ["R7"], contract("2026-01-01", "2026-12-31", "7300.00", [("2026-10-01", "-2000.00", "2026-12-31")])),
 ("two changes in the same month",
  ["R2", "R3", "R4"], contract("2026-01-01", "2026-12-31", "10000.00", [("2026-05-08", "750.00", "2026-12-31"), ("2026-05-22", "-333.33", "2027-01-15")])),
 ("a leap year: February has 29 days",
  ["R1", "R2"], contract("2028-01-15", "2028-04-14", "777.77")),
 ("twelve months of a price that leaves cents: earned to date is rounded, not the months (tempting: a last month that takes the difference)",
  ["R2"], contract("2026-01-01", "2026-12-31", "999.99")),
 ("a refund of 0%: the whole rest is the fee of that month",
  ["R5"], contract("2026-01-20", "2026-07-19", "5430.10", cancelled=("2026-03-31", "0"))),
 ("a refund that ends in half a cent is rounded up: 33% of 50.50 is 16.665 -> 16.67 (tempting: banker's, 16.66)",
  ["R5"], contract("2026-04-01", "2026-04-30", "75.75", cancelled=("2026-04-10", "33"))),
 ("three years with 20 changes, one of them each month or two, up and down",
  ["R1", "R2", "R3", "R4", "R6"],
  contract("2026-02-10", "2028-02-09", "86400.00",
           [("20%02d-%02d-%02d" % (26 + (2 + i) // 12, (2 + i) % 12 + 1, 1 + (i * 7) % 28), "%d.%02d" % (1200 - 310 * (i % 7), 13 * i % 100), "2029-01-%02d" % (31 - i))
            for i in range(20)], number="SC-2210")),
 ("a long contract with three changes, cancelled in the fourth terms",
  ["R1", "R2", "R3", "R4", "R5", "R6"],
  contract("2026-01-12", "2027-01-11", "18250.00",
           [("2026-03-20", "2400.00", "2027-01-11"), ("2026-07-01", "-1800.75", "2027-03-31"), ("2026-11-15", "999.99", "2027-06-30")],
           ("2027-02-18", "62.5"), number="SC-0077")),
]

GOOD = contract("2026-01-01", "2026-12-31", "3650.00", [("2026-07-01", "920.00", "2026-12-31")], ("2026-10-31", "50"))


def changed(**fields):
    return {**json.loads(json.dumps(GOOD)), **fields}


def without(field):
    return {k: v for k, v in GOOD.items() if k != field}


def change(**fields):
    return changed(changes=[{**GOOD["changes"][0], **fields}])


TEXT = json.dumps(GOOD, indent=1)

BAD = [
 ("amount as number", "the amount of the change is written as the number 920.00", TEXT.replace('"920.00"', "920.00")),
 ("third decimal", "a price of 3650.125", changed(price=eur("3650.125"))),
 ("unknown field", "a change with a field `reason`", change(reason="more users")),
 ("key twice", "the price is written twice", TEXT.replace(' "changes"', ' "price": {"amount": "3560.00", "currency": "EUR"},\n "changes"')),
 ("other currency", "the change is billed in GBP", change(added={"amount": "920.00", "currency": "GBP"})),
 ("missing field", "no list of changes", without("changes")),
 ("missing field", "the change does not say its new last day", changed(changes=[{"effective": "2026-07-01", "added": eur("920.00")}])),
 ("broken rule", "the change starts on the first day of the contract", change(effective="2026-01-01")),
 ("broken rule", "the change starts on the day after the contract has ended", change(effective="2027-01-01", new_end="2027-06-30")),
 ("broken rule", "the last day of service is before the first day of the change", changed(cancellation={"last_day": "2026-06-30", "refund_pct": "50"})),
 ("broken rule", "a refund of 101%", changed(cancellation={"last_day": "2026-10-31", "refund_pct": "101"})),
 ("broken rule", "a price of 0.00", changed(price=eur("0.00"))),
 ("wrong kind", "the contract ends on 2026-11-31", changed(end="2026-11-31")),
 ("wrong kind", "the changes are one object and not a list", changed(changes=GOOD["changes"][0])),
]

# Worked out by hand from the ticket, before the references were run. One row per month:
# revenue, fee, deferred; then total revenue, total fees, refund.
HAND = {
 # 1000/90 a day. 31 days: 344.44; 59 days: 655.555 -> 655.56; 90 days: 1000. Months: 344.44, 311.12, 344.44.
 "public example 1": ([("344.44", "0", "655.56"), ("311.12", "0", "344.44"), ("344.44", "0", "0")], "1000.00", "0", "0"),
 # 10 a day: April 300; 1 to 10 May 100; 910 - 400 = 510, half of it back.
 "public example 2": ([("300.00", "0", "610.00"), ("100.00", "255.00", "0")], "400.00", "255.00", "255.00"),
 # 10 a day to 30 June, day 181: 1810. Rest 3650 - 1810 + 920 = 2760 over 184 days: 15 a day.
 # Deferred: 3340, 3060, 2750, 2450, 2140, 1840 (the change is not billed yet), then 2760 - 465 = 2295, 1830, 1380, 915, 465, 0.
 "a change on 1 July": ([("310.00", "0", "3340.00"), ("280.00", "0", "3060.00"), ("310.00", "0", "2750.00"), ("300.00", "0", "2450.00"),
                         ("310.00", "0", "2140.00"), ("300.00", "0", "1840.00"), ("465.00", "0", "2295.00"), ("465.00", "0", "1830.00"),
                         ("450.00", "0", "1380.00"), ("465.00", "0", "915.00"), ("450.00", "0", "465.00"), ("465.00", "0", "0")], "4570.00", "0", "0"),
 # 10 a day, 15 days: 150. Rest 460 + 90 = 550 over 16 April to 14 June = 15 + 31 + 14 = 60 days.
 # 15 days: 137.50; 46 days: 421.666.. -> 421.67; so April 287.50, May 284.17, June 128.33. Deferred 412.50, 128.33, 0.
 "a change in the middle": ([("287.50", "0", "412.50"), ("284.17", "0", "128.33"), ("128.33", "0", "0")], "700.00", "0", "0"),
 # The same up to 20 May: 35 of 60 days, 320.8333 -> 320.83; May 183.33. Rest 229.17; 40% = 91.668 -> 91.67; fee 137.50.
 "the same contract cancelled": ([("287.50", "0", "412.50"), ("183.33", "137.50", "0")], "470.83", "137.50", "91.67"),
 # 10 a day; January 310, 590 left, all taken away.
 "a change takes away exactly": ([("310.00", "0", "590.00"), ("0", "0", "0"), ("0", "0", "0")], "310.00", "0", "0"),
 # 75.75 * 10 / 30 = 25.25; rest 50.50; 33% = 16.665 -> 16.67; fee 33.83.
 "a refund that ends": ([("25.25", "33.83", "0")], "25.25", "33.83", "16.67"),
 # 10 a day in September: 300, rest 610 + 305 = 915 over 61 days = 15 a day; 1 October 15; rest 900, half back.
 "cancelled on the first day of a change": ([("300.00", "0", "610.00"), ("15.00", "450.00", "0")], "315.00", "450.00", "450.00"),
}


def hand_view(result):
    a = lambda m: m["amount"]
    return ([(a(l["revenue"]), a(l["cancellation_fee"]), a(l["deferred"])) for l in result["months"]],
            a(result["total_revenue"]), a(result["total_fees"]), a(result["refund"]))
