"""Input rows of t56. Each document is exactly what the solution receives (a str is the text itself).
Expected results come from ref.py; HAND holds results worked out by hand, which parity.py compares with them."""
import json


def eur(s):
    return {"amount": s, "currency": "EUR"}


def loan(amount, rate, months, instalment, first_due, holidays=(), extras=()):
    return {"loan": eur(amount), "annual_rate": rate, "months": months, "instalment": eur(instalment),
            "first_due": first_due, "holidays": list(holidays),
            "extra_repayments": [{"number": n, "amount": eur(a)} for n, a in extras]}


PUBLIC = [
 ("public example 1", loan("1000.00", "12", 4, "260.00", "2026-03-15", extras=[(2, "80.00")])),
 ("public example 2", loan("600.00", "6", 12, "250.00", "2026-09-01")),
 ("public example 3", loan("5000.00", "4", 24, "220.00", "2026-01-10", extras=[(2, "300.00"), (5, "300.00")])),
]

BUSINESS = [
 ("a holiday: its interest is set aside without interest on it, 8.10 again in the next month (tempting: added to the loan, 8.18); the last instalment is larger",
  ["R4", "R5", "R7"], loan("1000.00", "12", 5, "200.00", "2026-01-10", [2])),
 ("a holiday does not move the end: the 4th and last instalment settles everything (tempting: a 5th month)",
  ["R5", "R7"], loan("900.00", "0", 4, "225.00", "2026-05-05", [3])),
 ("an extra repayment in a holiday month goes to the loan in full (tempting: first to the interest set aside)",
  ["R4", "R6"], loan("1000.00", "12", 4, "300.00", "2026-01-10", [2], [(2, "50.00")])),
 ("due on the 31st: 28 February, then again 31 March (tempting: 28 March, counted from the date before)",
  ["R1"], loan("1000.00", "0", 5, "200.00", "2026-01-31")),
 ("due on the 30th in a leap year, over the turn of the year",
  ["R1", "R2"], loan("2400.00", "5.5", 6, "405.00", "2027-10-30")),
 ("an instalment below the interest: the uncovered interest stays set aside, nothing is repaid, and the last instalment settles it all (tempting: a negative repayment)",
  ["R3", "R7"], loan("10000.00", "12", 3, "90.00", "2026-02-01")),
 ("two holidays in a row: the next instalment pays three months of interest first",
  ["R3", "R4"], loan("6000.00", "8", 12, "530.00", "2026-04-15", [4, 5])),
 ("two holidays and a small instalment: the interest set aside is paid off over several months",
  ["R3", "R4"], loan("12000.00", "9", 10, "120.00", "2026-04-15", [1, 2])),
 ("extra repayments in November and January: two calendar years, each within its 10% (tempting: 12 months from the start)",
  ["R8"], loan("8000.00", "3", 18, "460.00", "2026-10-05", extras=[(2, "800.00"), (4, "800.00")])),
 ("extra repayments in instalments 3 and 14, both due in 2027: together above 10%, refused (tempting: two loan years, so in order)",
  ["R8"], loan("8000.00", "3", 24, "350.00", "2026-11-05", extras=[(3, "500.00"), (14, "400.00")])),
 ("late extra repayment of exactly 10% of the original loan, far more than 10% of the rest: in order (tempting: refused)",
  ["R8", "R9"], loan("3000.00", "6", 12, "258.00", "2026-01-20", extras=[(10, "300.00")])),
 ("one cent above 10% of the original loan: refused",
  ["R8"], loan("3000.00", "6", 12, "258.00", "2026-01-20", extras=[(3, "300.01")])),
 ("an extra repayment that equals what is left: an early settlement, refused",
  ["R9"], loan("1000.00", "0", 10, "100.00", "2026-01-20", extras=[(9, "100.00")])),
 ("an extra repayment one cent below what is left: one line of 0.01 follows",
  ["R9", "R7"], loan("1000.00", "0", 10, "100.00", "2026-01-20", extras=[(9, "99.99")])),
 ("an extra repayment after the loan has ended by itself: refused (tempting: ignored)",
  ["R9"], loan("600.00", "6", 12, "250.00", "2026-09-01", extras=[(8, "20.00")])),
 ("a holiday granted for a month after the loan has ended has no effect",
  ["R7"], loan("600.00", "6", 12, "250.00", "2026-09-01", [6], [(1, "60.00")])),
 ("the agreed instalment is exactly the rest: the loan ends there, with no line of 0.00 after it",
  ["R7"], loan("1000.00", "0", 6, "250.00", "2026-06-30")),
 ("half cents of interest are rounded up: 0.625 -> 0.63, 0.125 -> 0.13 (tempting: banker's, 0.62 and 0.12)",
  ["R2"], loan("250.00", "3", 3, "200.63", "2026-06-15")),
 ("the first month is a holiday",
  ["R4", "R5"], loan("4800.00", "4.8", 8, "620.00", "2026-08-31", [1], [(3, "200.00")])),
 ("a loan of 30 months with three holidays and extra repayments in three years",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8"],
  loan("24500.00", "4.35", 30, "870.00", "2026-01-31", [7, 8, 19],
       [(2, "500.00"), (6, "750.50"), (7, "1000.00"), (12, "199.50"), (13, "1200.00"), (19, "300.00"), (25, "2450.00")])),
 ("a loan of 24 months with 16 extra repayments that end it early",
  ["R2", "R6", "R7", "R8"],
  loan("36000.00", "6.9", 24, "1610.00", "2026-05-29", [10],
       [(n, "%d.%02d" % (150 + 12 * n, 7 * n % 100)) for n in range(1, 17)])),
]

GOOD = loan("9000.00", "5", 12, "780.00", "2026-03-15", [4], [(2, "250.00")])


def changed(**fields):
    return {**json.loads(json.dumps(GOOD)), **fields}


def without(field):
    return {k: v for k, v in GOOD.items() if k != field}


TEXT = json.dumps(GOOD, indent=1)

BAD = [
 ("amount as number", "the loan is written as the number 9000.00", TEXT.replace('"9000.00"', "9000.00")),
 ("third decimal", "an extra repayment of 250.005", changed(extra_repayments=[{"number": 2, "amount": eur("250.005")}])),
 ("unknown field", "an extra repayment with a field `note`", changed(extra_repayments=[{"number": 2, "amount": eur("250.00"), "note": "bonus"}])),
 ("key twice", "the instalment is written twice", TEXT.replace(' "first_due"', ' "instalment": {"amount": "700.00", "currency": "EUR"},\n "first_due"')),
 ("other currency", "the instalment is in CHF", changed(instalment={"amount": "780.00", "currency": "CHF"})),
 ("missing field", "no list of holidays", without("holidays")),
 ("missing field", "an extra repayment without its number", changed(extra_repayments=[{"amount": eur("250.00")}])),
 ("broken rule", "an extra repayment of 0.00", changed(extra_repayments=[{"number": 2, "amount": eur("0.00")}])),
 ("broken rule", "the last instalment as a holiday", changed(holidays=[12])),
 ("broken rule", "the same holiday twice", changed(holidays=[4, 4])),
 ("broken rule", "two extra repayments with instalment 2", changed(extra_repayments=[{"number": 2, "amount": eur("100.00")}, {"number": 2, "amount": eur("50.00")}])),
 ("broken rule", "a rate of 25.1%", changed(annual_rate="25.1")),
 ("wrong kind", "the number of instalments is the text \"12\"", changed(months="12")),
 ("wrong kind", "the first due date is 2026-02-30", changed(first_due="2026-02-30")),
]

# Worked out by hand from the ticket, before the references were run. One row per line:
# interest, payment, principal, extra, interest set aside, balance; then total interest and total paid.
HAND = {
 # 12% a year is 1% a month. 1000 -> 10.00; 260 - 10 = 250; 750. 7.50; 252.50; 497.50 - 80 = 417.50. 4.175 -> 4.18;
 # 255.82; 161.68. 1.6168 -> 1.62; 161.68 + 1.62 = 163.30. Check: 1000 + 23.30 = 1023.30 = 780 + 80 + 163.30.
 "public example 1": ([("10.00", "260.00", "250.00", "0", "0", "750.00"), ("7.50", "260.00", "252.50", "80.00", "0", "417.50"),
                       ("4.18", "260.00", "255.82", "0", "0", "161.68"), ("1.62", "163.30", "161.68", "0", "0", "0")], "23.30", "1023.30"),
 # 0.5% a month. 3.00; 247; 353. 1.765 -> 1.77; 248.23; 104.77. 0.52385 -> 0.52; 105.29 <= 250: settled.
 "public example 2": ([("3.00", "250.00", "247.00", "0", "0", "353.00"), ("1.77", "250.00", "248.23", "0", "0", "104.77"),
                       ("0.52", "105.29", "104.77", "0", "0", "0")], "5.29", "605.29"),
 # 10.00; 190; 810. Holiday: 8.10 set aside. 8.10 on 810 again; 16.20 interest paid, 183.80; 626.20. 6.262 -> 6.26;
 # 193.74; 432.46. Last: 4.3246 -> 4.32; 436.78. Interest 10 + 8.10 + 8.10 + 6.26 + 4.32 = 36.78.
 "a holiday: its": ([("10.00", "200.00", "190.00", "0", "0", "810.00"), ("8.10", "0", "0", "0", "8.10", "810.00"),
                     ("8.10", "200.00", "183.80", "0", "0", "626.20"), ("6.26", "200.00", "193.74", "0", "0", "432.46"),
                     ("4.32", "436.78", "432.46", "0", "0", "0")], "36.78", "1036.78"),
 # 10.00; 290; 710. Holiday: 7.10 aside, 710 - 50 = 660. 6.60; interest paid 13.70, 286.30; 373.70. 3.737 -> 3.74; 377.44.
 "an extra repayment in a holiday month": ([("10.00", "300.00", "290.00", "0", "0", "710.00"), ("7.10", "0", "0", "50.00", "7.10", "660.00"),
                     ("6.60", "300.00", "286.30", "0", "0", "373.70"), ("3.74", "377.44", "373.70", "0", "0", "0")], "27.44", "1027.44"),
 # 100.00 a month on 10000; 90 paid, 10 stays; again, 20 stays; last: 100 + 20 + 10000 = 10120.
 "an instalment below the interest": ([("100.00", "90.00", "0", "0", "10.00", "10000.00"), ("100.00", "90.00", "0", "0", "20.00", "10000.00"),
                     ("100.00", "10120.00", "10000.00", "0", "0", "0")], "300.00", "10300.00"),
 # 0.25% a month. 250 -> 0.625 -> 0.63; 200.00; 50. 50 -> 0.125 -> 0.13; 50.13 <= 200.63: settled.
 "half cents": ([("0.63", "200.63", "200.00", "0", "0", "50.00"), ("0.13", "50.13", "50.00", "0", "0", "0")], "0.76", "250.76"),
 # No interest: 225, 225, holiday, then the last one takes 450.
 "a holiday does not move": ([("0", "225.00", "225.00", "0", "0", "675.00"), ("0", "225.00", "225.00", "0", "0", "450.00"),
                     ("0", "0", "0", "0", "0", "450.00"), ("0", "450.00", "450.00", "0", "0", "0")], "0", "900.00"),
}


def hand_view(result):
    a = lambda m: m["amount"]
    return ([(a(l["interest"]), a(l["payment"]), a(l["principal"]), a(l["extra"]), a(l["interest_set_aside"]), a(l["balance"]))
             for l in result["lines"]], a(result["total_interest"]), a(result["total_paid"]))
