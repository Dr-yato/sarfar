"""The documents of t54 (see make_rules_cases.py). The expected results come from ref.py.

Worked out by hand, from the ticket alone, before the reference was run (tiers 1% from 10,000.00, 3% from 50,000.00
unless the case says otherwise):

* PUBLIC 1: 48,000 + 14,500 - 2,500 = 60,000. 40,000 at 1% = 400, 10,000 at 3% = 300. 700 - 300 = 400.
* BUSINESS 1 (returns go with their invoice): 20,000 less the 5,000 returned in January 2026 = 15,000: 50.00. The
  return of 3,000 in 2025 is for an invoice of 2024. By the dates of the returns it would be 17,000 and 70.00.
* BUSINESS 2 (rounded once): 1.5% of 1,000.30 = 15.0045, 2.5% of 1,000.18 = 25.0045, together 40.009 -> 40.01.
  Rounded for each tier: 15.00 + 25.00 = 40.00.
* BUSINESS 3 (half a cent): 1% of 50.50 = 0.505 -> 0.51.
* BUSINESS 4 (joined 20 May): the invoice of 19 May does not count; 11,000 gives 10.00. Minimum 1,000 x 8 / 12 =
  666.67. To pay 666.67.
* BUSINESS 5 (no turnover): 8,000 bought and returned: no rebate in spite of the minimum of 500; 100 carried forward.
* BUSINESS 6 (minimum before the payment on account): 20.00 or 150.00, so 150.00 - 140.00 = 10.00.
* BUSINESS 10 (joined in October, half a cent): 100.02 x 3 / 12 = 25.005 -> 25.01. In December: 100.02 / 12 = 8.335 -> 8.34.
"""
import copy, json


def eur(s):
    return {"amount": s, "currency": "EUR"}


def cust(number, minimum="0.00", paid="0.00", joined="2019-06-14"):
    return {"customer_id": number, "joined_on": joined, "guaranteed_minimum": eur(minimum), "paid_on_account": eur(paid)}


def inv(number, customer, day, amount):
    return {"number": number, "customer_id": customer, "kind": "invoice", "dated": day, "amount": eur(amount), "invoice_number": None}


def ret(number, customer, day, amount, invoice):
    return {"number": number, "customer_id": customer, "kind": "return", "dated": day, "amount": eur(amount), "invoice_number": invoice}


def req(customers, documents, tiers=(("10000.00", "1"), ("50000.00", "3")), year=2025):
    return {"for_year": year, "tiers": [{"start": eur(s), "pct": p} for s, p in tiers], "customers": customers, "documents": documents}


PUBLIC = [
 ("two invoices and a return, part of the rebate already paid",
  req([cust("K-10", paid="300.00")], [inv("4001", "K-10", "2025-02-11", "48000.00"), inv("4002", "K-10", "2025-06-03", "14500.00"),
      ret("9001", "K-10", "2025-06-20", "2500.00", "4002")])),
 ("the guaranteed minimum is more than the tiers give",
  req([cust("K-20", "150.00")], [inv("4010", "K-20", "2025-03-05", "12000.00")])),
 ("more returned than was invoiced: refused",
  req([cust("K-30")], [inv("4020", "K-30", "2025-05-05", "900.00"), ret("9010", "K-30", "2025-05-12", "600.00", "4020"), ret("9011", "K-30", "2025-05-19", "400.00", "4020")])),
]


def many():
    """7 customers and 32 documents, dated from November 2024 to February 2026."""
    ids = ["K-70", "K-12", "K-55", "K-03", "K-41", "K-29", "K-88"]
    customers = [cust("K-70", "0.00", "250.00"), cust("K-12", "400.00", "0.00", "2025-03-31"), cust("K-55", "120.00", "500.00"),
                 cust("K-03", "0.00", "0.00", "2025-07-01"), cust("K-41", "750.00", "100.00", "2024-12-31"), cust("K-29"), cust("K-88", "90.00", "90.00", "2025-12-31")]
    documents = []
    for i in range(24):
        month = (10 + i * 3) % 14
        day = f"{2024 + (10 + month) // 12}-{(10 + month) % 12 + 1:02}-{1 + (i * 5) % 28:02}"
        documents.append(inv(f"{5000 + i}", ids[i % 6], day, f"{1900 + (i * 7919) % 23000}.{(i * 41) % 100:02}"))
    for i in range(8):
        of = documents[i * 3]
        day = f"2025-{6 + i % 7:02}-15" if of["dated"] < "2025-06" else f"2026-0{1 + i % 2}-2{i}"
        documents.insert(i * 3, ret(f"{9100 + i}", of["customer_id"], max(day, of["dated"]), f"{180 + i * 97}.{(i * 13) % 100:02}", of["number"]))
    return req(customers, documents, (("5000.00", "0.75"), ("12500.00", "1.5"), ("30000.00", "2.25"), ("45000.00", "4")))


BUSINESS = [
 ("a return next January for an invoice of the year counts, a return in the year for an older invoice does not (tempting: by the date of the return)",
  ["R1"], req([cust("K-1")], [inv("1", "K-1", "2024-11-30", "4000.00"), ret("2", "K-1", "2025-02-01", "3000.00", "1"), inv("3", "K-1", "2025-12-10", "20000.00"), ret("4", "K-1", "2026-01-15", "5000.00", "3")])),
 ("two parts of 0.45 of a cent each: the rebate is rounded once, 40.01 (tempting: each tier rounded, 40.00)",
  ["R2"], req([cust("K-1")], [inv("1", "K-1", "2025-01-10", "2000.48")], (("0.00", "1.5"), ("1000.30", "2.5")))),
 ("exactly half a cent is rounded up: 0.505 -> 0.51 (tempting: banker's rounding)",
  ["R2"], req([cust("K-1")], [inv("1", "K-1", "2025-01-10", "10050.50")])),
 ("joined on 20 May: earlier invoices do not count, and the minimum is for 8 months (tempting: count them; 7 months; the full minimum)",
  ["R1", "R3"], req([cust("K-1", "1000.00", joined="2025-05-20")], [inv("1", "K-1", "2025-05-19", "30000.00"), inv("2", "K-1", "2025-05-20", "11000.00")])),
 ("everything was returned: no rebate in spite of the minimum, the payment on account is carried forward (tempting: the minimum)",
  ["R3", "R4"], req([cust("K-1", "500.00", "100.00")], [inv("1", "K-1", "2025-04-01", "8000.00"), ret("2", "K-1", "2025-04-20", "8000.00", "1")])),
 ("the minimum is compared before the payment on account is taken off: 10.00 to pay (tempting: 150.00)",
  ["R3", "R4"], req([cust("K-1", "150.00", "140.00")], [inv("1", "K-1", "2025-04-01", "12000.00")])),
 ("more paid on account than the rebate: the excess is carried forward",
  ["R4"], req([cust("K-1", "0.00", "450.25"), cust("K-2", "0.00", "100.00")], [inv("1", "K-1", "2025-04-01", "50000.00"), inv("2", "K-2", "2025-04-01", "20000.00")])),
 ("turnover exactly at the start of a tier, a euro above it, and a euro below the first (boundary)",
  ["R2"], req([cust("K-1"), cust("K-2"), cust("K-3")], [inv("1", "K-1", "2025-01-01", "50000.00"), inv("2", "K-2", "2025-12-31", "50001.00"), inv("3", "K-3", "2025-06-30", "9999.00")])),
 ("joined in June of an earlier year: the full minimum (tempting: 7 twelfths)",
  ["R3"], req([cust("K-1", "1200.00", joined="2024-06-14")], [inv("1", "K-1", "2025-01-02", "15000.00")])),
 ("joined in October, in December, and in January: 3, 1, and 12 twelfths, rounded to the cent",
  ["R3"], req([cust("K-1", "100.02", joined="2025-10-31"), cust("K-2", "100.02", joined="2025-12-31"), cust("K-3", "100.02", joined="2025-01-31")],
      [inv("1", "K-1", "2025-10-31", "50.00"), inv("2", "K-2", "2025-12-31", "50.00"), inv("3", "K-3", "2025-02-01", "50.00")])),
 ("customers without any document, not in order of their numbers",
  ["R3", "R5"], req([cust("K-9", "300.00", "75.00"), cust("K-2"), cust("K-5", "20.00")], [inv("1", "K-5", "2025-08-08", "10.00")])),
 ("a tier of 0 percent in the middle, and one that starts at zero",
  ["R2"], req([cust("K-1")], [inv("1", "K-1", "2025-08-08", "30000.00"), inv("2", "K-1", "2025-09-09", "12345.67")], (("0.00", "2"), ("10000.00", "0"), ("40000.00", "5")))),
 ("a return for an invoice from before the customer joined changes nothing",
  ["R1"], req([cust("K-1", joined="2025-03-01")], [inv("1", "K-1", "2025-02-15", "5000.00"), inv("2", "K-1", "2025-03-01", "18000.00"), ret("3", "K-1", "2025-03-10", "4000.00", "1")])),
 ("the return is listed before its invoice", ["R1"], req([cust("K-1")], [ret("2", "K-1", "2025-05-20", "1500.00", "1"), inv("1", "K-1", "2025-05-01", "21500.00")])),
 ("7 customers, 32 documents, 4 tiers", ["R1", "R2", "R3", "R4", "R5"], many()),
 ("the same documents without the minimum and the payments", ["R1", "R2", "R5"],
  {**many(), "customers": [cust(c["customer_id"]) for c in many()["customers"]]}),
]


def changed(document, *path_and_value):
    *path, value = path_and_value
    d = copy.deepcopy(document)
    at = d
    for k in path[:-1]:
        at = at[k]
    if value is None:
        del at[path[-1]]
    else:
        at[path[-1]] = value
    return d


GOOD = PUBLIC[0][1]
BAD = [
 ("amount as number", "an invoice amount written as a number", changed(GOOD, "documents", 0, "amount", "amount", 48000)),
 ("third decimal", "a guaranteed minimum finer than a cent", changed(GOOD, "customers", 0, "guaranteed_minimum", "amount", "99.999")),
 ("unknown field", "a name of a customer, which the document does not have", changed(GOOD, "customers", 0, "name", "Meyer KG")),
 ("key twice", "the percentage of a tier written twice", json.dumps(GOOD, indent=1).replace('"pct": "3"', '"pct": "3",\n   "pct": "2"')),
 ("other currency", "an invoice in pounds", changed(GOOD, "documents", 1, "amount", "currency", "GBP")),
 ("missing field", "a customer without the day of joining", changed(GOOD, "customers", 0, "joined_on", None)),
 ("broken rule", "more returned than was invoiced, on an invoice of the year before (tempting: check only what counts)",
  req([cust("K-1")], [inv("1", "K-1", "2024-10-01", "700.00"), ret("2", "K-1", "2024-12-01", "350.00", "1"), ret("3", "K-1", "2025-01-10", "350.01", "1"), inv("4", "K-1", "2025-02-02", "15000.00")])),
 ("broken rule", "a return for another customer's invoice",
  req([cust("K-1"), cust("K-2")], [inv("1", "K-1", "2025-03-01", "700.00"), ret("2", "K-2", "2025-03-05", "70.00", "1")])),
 ("broken rule", "a return dated before its invoice", changed(GOOD, "documents", 2, "dated", "2025-06-02")),
 ("broken rule", "a return that names no invoice", changed(GOOD, "documents", 2, "invoice_number", None)),
 ("broken rule", "tiers out of order", req([cust("K-1")], [], (("50000.00", "3"), ("10000.00", "1")))),
 ("broken rule", "a customer who joined after the year", changed(GOOD, "customers", 0, "joined_on", "2026-01-01")),
 ("broken rule", "a document of a customer who is not in the request", changed(GOOD, "documents", 0, "customer_id", "K-11")),
 ("impossible date", "an invoice of 31 June", changed(GOOD, "documents", 1, "dated", "2025-06-31")),
]
