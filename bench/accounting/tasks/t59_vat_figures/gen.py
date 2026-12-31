"""Input rows of t59. Each document is exactly what the solution receives (a str is the text itself).
Expected results come from ref.py; HAND holds results worked out by hand, which parity.py compares with them."""
import json, random


def eur(s):
    return {"amount": s, "currency": "EUR"}


def doc(number, kind, supplied, dated, net, rate, vat):
    kind = {"SI": "SalesInvoice", "SC": "SalesCreditNote", "PI": "PurchaseInvoice", "PC": "PurchaseCreditNote"}[kind]
    return {"number": number, "kind": kind, "supplied": supplied, "dated": dated, "net": eur(net), "rate": rate, "vat": eur(vat)}


def debt(invoice, due, written_off, unpaid, rate="19"):
    return {"invoice": invoice, "due": due, "written_off": written_off, "unpaid": eur(unpaid), "rate": rate}


def period(documents, debts=(), corrections=(), limit="5000.00", start="2026-01-01", end="2026-03-31", rates=("19", "7")):
    return {"period_start": start, "period_end": end, "rates": list(rates), "documents": list(documents), "bad_debts": list(debts),
            "corrections": [{"period_end": e, "amount": eur(a)} for e, a in corrections], "correction_limit": eur(limit)}


def many(seed, n, first, last):
    """`n` documents around a period of the days `first` to `last` of 2026, always the same for one seed."""
    from datetime import date, timedelta
    rng, out = random.Random(seed), []
    for i in range(n):
        kind = rng.choice(["SI", "SI", "SI", "SC", "PI", "PI", "PC"])
        supplied = date(2026, 1, 1) + timedelta(days=rng.randrange(first - 20, last + 15))
        dated = supplied + timedelta(days=rng.randrange(-5, 25))
        net, rate = rng.randrange(1500, 480000), rng.choice(["20", "10", "5.5", "2.1"])
        vat = round(net * float(rate) / 100) + rng.choice([-1, 0, 0, 1])
        out.append(doc("%s-%03d" % (kind[0], 101 + i), kind, supplied.isoformat(), dated.isoformat(),
                       "%d.%02d" % divmod(net, 100), rate, "%d.%02d" % divmod(vat, 100)))
    return out


FEB = "2026-02-10"

PUBLIC = [
 ("public example 1", period([doc("S-1", "SI", FEB, FEB, "1000.50", "19", "190.10"), doc("S-2", "SI", "2026-02-12", "2026-02-12", "200.00", "7", "14.00"),
                              doc("P-1", "PI", "2026-02-03", "2026-02-05", "300.00", "19", "57.00")])),
 ("public example 2", period([doc("S-7", "SI", FEB, FEB, "500.80", "19", "95.15"), doc("S-8", "SC", FEB, "2026-02-20", "120.30", "19", "22.86"),
                              doc("P-4", "PI", "2026-01-15", "2026-01-19", "500.53", "19", "95.10"), doc("P-5", "PC", "2026-01-15", "2026-02-02", "50.00", "19", "9.50")],
                             corrections=[("2025-12-31", "30.00")])),
 ("public example 3", period([doc("S-1", "SI", FEB, FEB, "1000.00", "19", "190.00")], corrections=[("2025-12-31", "5200.00")])),
]

BUSINESS = [
 ("our invoices go by the supply: dated 2 April for a supply on 28 March is in, dated 5 January for a supply on 30 December is out",
  ["R1", "R2"], period([doc("S-1", "SI", "2026-03-28", "2026-04-02", "800.00", "19", "152.00"), doc("S-2", "SI", "2025-12-30", "2026-01-05", "600.00", "19", "114.00")])),
 ("suppliers' invoices go by the later of supply and receipt (tempting: by the supply, or by the receipt alone)",
  ["R1", "R2"], period([doc("P-1", "PI", "2026-03-30", "2026-04-03", "400.00", "19", "76.00"), doc("P-2", "PI", "2025-12-20", "2026-01-08", "100.00", "19", "19.00"),
                        doc("P-3", "PI", "2026-04-02", "2026-03-20", "200.00", "19", "38.00"), doc("P-4", "PI", "2026-03-31", "2026-03-31", "50.00", "7", "3.50")])),
 ("credit notes go by their own day: for a supply of last year in, dated after the period out",
  ["R1", "R3"], period([doc("S-1", "SI", FEB, FEB, "2000.00", "19", "380.00"), doc("S-2", "SC", "2025-11-14", "2026-01-20", "500.00", "19", "95.00"),
                        doc("S-3", "SC", "2026-03-15", "2026-04-01", "300.00", "19", "57.00"), doc("P-1", "PC", "2025-12-01", "2026-02-01", "80.00", "19", "15.20"),
                        doc("P-2", "PC", "2026-03-20", "2026-04-07", "10.00", "19", "1.90")])),
 ("the cents are dropped once from the total of a rate: 3 x 100.50 -> 301 (tempting: 300, or 301.50)",
  ["R3"], period([doc("S-%d" % i, "SI", FEB, FEB, "100.50", "19", "19.10") for i in (1, 2, 3)])),
 ("the printed VAT of our own invoices is not used, that of suppliers is, odd as it may be",
  ["R3", "R4"], period([doc("S-1", "SI", FEB, FEB, "99.99", "19", "19.00"), doc("P-1", "PI", FEB, FEB, "99.99", "19", "18.99"), doc("P-2", "PI", FEB, FEB, "33.33", "7", "2.34")])),
 ("more credit notes than sales: -120.70 becomes -120, tax -22.80, a refund (tempting: -121)",
  ["R3"], period([doc("S-1", "SC", "2025-12-11", "2026-01-11", "120.70", "19", "22.93")])),
 ("a bad debt of 1,190.00 with VAT lowers the base by 1,000.00 (tempting: by 1,190.00)",
  ["R5"], period([doc("S-1", "SI", FEB, FEB, "3000.00", "19", "570.00")], [debt("S-0412", "2025-09-15", "2026-02-01", "1190.00")])),
 ("six months to the day: due on 30 September and 1 October 2025, written off alike; the first counts, the second waits",
  ["R5"], period([doc("S-1", "SI", FEB, FEB, "5000.00", "7", "350.00")], [debt("S-0500", "2025-09-30", "2026-03-02", "107.00", "7"), debt("S-0501", "2025-10-01", "2026-03-02", "214.00", "7")])),
 ("six months after 31 December is 30 June, the last day of the second quarter; due on 1 January waits",
  ["R5"], period([doc("S-1", "SI", "2026-05-05", "2026-05-05", "900.00", "19", "171.00")], [debt("S-0610", "2025-12-31", "2026-06-30", "238.00"), debt("S-0611", "2026-01-01", "2026-06-30", "119.00")],
                 start="2026-04-01", end="2026-06-30")),
 ("written off after the period waits, written off in an earlier period and now six months old counts (tempting: six months after the write-off)",
  ["R5"], period([doc("S-1", "SI", FEB, FEB, "900.00", "19", "171.00")], [debt("S-0300", "2025-07-01", "2026-04-02", "119.00"), debt("S-0301", "2025-09-10", "2025-12-15", "238.00")])),
 ("the net amount in each bad debt is rounded: three of 10.00 at 7% are 3 x 9.35 = 28.05 (tempting: 30.00 / 1.07 = 28.04)",
  ["R5", "R3"], period([doc("S-1", "SI", FEB, FEB, "128.04", "7", "8.96")], [debt("K-%d" % i, "2025-06-01", "2026-01-31", "10.00", "7") for i in (1, 2, 3)])),
 ("corrections of 7,000.00 and -4,000.00 with a limit of 5,000.00: together 3,000.00, in order (tempting: refused)",
  ["R6"], period([doc("S-1", "SI", FEB, FEB, "100.00", "19", "19.00")], corrections=[("2025-09-30", "7000.00"), ("2025-12-31", "-4000.00")])),
 ("corrections of 3,000.00 and 2,500.00 with a limit of 5,000.00: together too much, refused (tempting: each is within the limit)",
  ["R6"], period([doc("S-1", "SI", FEB, FEB, "100.00", "19", "19.00")], corrections=[("2025-09-30", "3000.00"), ("2025-12-31", "2500.00")])),
 ("overpaid by one cent more than the limit: refused (tempting: only VAT owed is limited)",
  ["R6"], period([doc("S-1", "SI", FEB, FEB, "100.00", "19", "19.00")], corrections=[("2025-12-31", "-5000.01")])),
 ("overpaid by exactly the limit: in order, and a refund",
  ["R6"], period([doc("S-1", "SI", FEB, FEB, "100.00", "19", "19.00")], corrections=[("2025-12-31", "-5000.00")])),
 ("a tax that ends in half a cent is rounded up: 45 at 2.1% is 0.945 -> 0.95 (tempting: banker's, 0.94)",
  ["R3", "R7"], period([doc("S-1", "SI", FEB, FEB, "45.00", "2.1", "0.95")], rates=("20", "10", "5.5", "2.1"))),
 ("nothing in the period: a line of 0.00 for each rate, everything left out or waiting",
  ["R1", "R5", "R7"], period([doc("S-1", "SI", "2026-04-01", "2026-04-01", "100.00", "19", "19.00")], [debt("S-0700", "2026-01-15", "2026-03-31", "50.00")])),
 ("a month with 25 documents, four rates, bad debts and corrections",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7"],
  period(many(3, 25, 90, 119), [debt("S-0088", "2025-08-31", "2026-02-27", "1320.55", "10"), debt("S-0090", "2025-10-31", "2026-04-02", "640.00", "20"), debt("S-0091", "2025-11-02", "2026-04-02", "77.70", "5.5")],
         [("2025-12-31", "812.40"), ("2026-01-31", "-1200.10"), ("2026-02-28", "55.05")], limit="1000.00", start="2026-04-01", end="2026-04-30", rates=("20", "10", "5.5", "2.1"))),
 ("a quarter with 30 documents",
  ["R1", "R2", "R3", "R4", "R7"], period(many(8, 30, 0, 89), rates=("2.1", "5.5", "10", "20"))),
]

GOOD = period([doc("S-1", "SI", FEB, FEB, "1000.00", "19", "190.00"), doc("P-1", "PI", FEB, "2026-02-12", "300.00", "19", "57.00")],
              [debt("S-0412", "2025-08-15", "2026-01-20", "119.00")], [("2025-12-31", "100.00")])


def changed(**fields):
    return {**json.loads(json.dumps(GOOD)), **fields}


def without(field):
    return {k: v for k, v in GOOD.items() if k != field}


def first_document(**fields):
    return changed(documents=[{**GOOD["documents"][0], **fields}] + GOOD["documents"][1:])


TEXT = json.dumps(GOOD, indent=1)

BAD = [
 ("amount as number", "the unpaid amount is written as the number 119.00", TEXT.replace('"119.00"', "119.00")),
 ("third decimal", "a printed VAT of 190.005", first_document(vat=eur("190.005"))),
 ("unknown field", "a document with a field `customer`", first_document(customer="10044")),
 ("key twice", "the rate of the bad debt is written twice", TEXT.replace('"unpaid"', '"rate": "7",\n   "unpaid"')),
 ("other currency", "a net amount in SEK", first_document(net={"amount": "1000.00", "currency": "SEK"})),
 ("missing field", "a document without the day of the supply", changed(documents=[{k: v for k, v in GOOD["documents"][0].items() if k != "supplied"}])),
 ("missing field", "no limit for corrections", without("correction_limit")),
 ("broken rule", "a rate of 16% that is not in force", first_document(rate="16")),
 ("broken rule", "a correction of the period itself", changed(corrections=[{"period_end": "2026-03-31", "amount": eur("100.00")}])),
 ("broken rule", "a credit note with a negative net amount", first_document(kind="SalesCreditNote", net=eur("-1000.00"))),
 ("broken rule", "a bad debt written off before it was due", changed(bad_debts=[debt("S-0412", "2025-08-15", "2025-08-14", "119.00")])),
 ("broken rule", "a document number twice", changed(documents=GOOD["documents"] + [doc("S-1", "PI", FEB, FEB, "10.00", "19", "1.90")])),
 ("wrong kind", "a document of the kind \"Invoice\"", first_document(kind="Invoice")),
 ("wrong kind", "a rate written \"19%\"", first_document(rate="19%")),
]

# Worked out by hand from the ticket, before the references were run:
# (base, tax) for each rate; output tax, input tax, corrections, payable; reported, left out, relieved, waiting.
HAND = {
 "public example 1": ([("1000", "190.00"), ("200", "14.00")], "204.00", "57.00", "0", "147.00", ["S-1", "S-2", "P-1"], [], [], []),
 # 500.80 - 120.30 = 380.50 -> 380; 72.20. 95.10 - 9.50 = 85.60. 72.20 - 85.60 + 30 = 16.60.
 "public example 2": ([("380", "72.20"), ("0", "0")], "72.20", "85.60", "30.00", "16.60", ["S-7", "S-8", "P-4", "P-5"], [], [], []),
 # P-1 received in April, P-3 supplied in April: out. 19.00 + 3.50.
 "suppliers' invoices": ([("0", "0"), ("0", "0")], "0", "22.50", "0", "-22.50", ["P-2", "P-4"], ["P-1", "P-3"], [], []),
 # 2000 - 500 = 1500 -> 285.00; input -15.20; payable 300.20.
 "credit notes go by": ([("1500", "285.00"), ("0", "0")], "285.00", "-15.20", "0", "300.20", ["S-1", "S-2", "P-1"], ["S-3", "P-2"], [], []),
 # 301.50 -> 301; 301 x 0.19 = 57.19.
 "the cents are dropped": ([("301", "57.19"), ("0", "0")], "57.19", "0", "0", "57.19", ["S-1", "S-2", "S-3"], [], [], []),
 "more credit notes": ([("-120", "-22.80"), ("0", "0")], "-22.80", "0", "0", "-22.80", ["S-1"], [], [], []),
 # 1190 / 1.19 = 1000; 3000 - 1000 = 2000 -> 380.00.
 "a bad debt of 1,190.00": ([("2000", "380.00"), ("0", "0")], "380.00", "0", "0", "380.00", ["S-1"], [], ["S-0412"], []),
 # 30 September + 6 months = 30 March: in. 1 October + 6 months = 1 April: waits. 107 / 1.07 = 100; 4900 x 0.07 = 343.
 "six months to the day": ([("0", "0"), ("4900", "343.00")], "343.00", "0", "0", "343.00", ["S-1"], [], ["S-0500"], ["S-0501"]),
 # 238 / 1.19 = 200; 700 x 0.19 = 133.
 "six months after 31 December": ([("700", "133.00"), ("0", "0")], "133.00", "0", "0", "133.00", ["S-1"], [], ["S-0610"], ["S-0611"]),
 # 10 / 1.07 = 9.3457 -> 9.35; 128.04 - 28.05 = 99.99 -> 99; 6.93. (With 28.04 it would be 100 and 7.00.)
 "the net amount in each": ([("0", "0"), ("99", "6.93")], "6.93", "0", "0", "6.93", ["S-1"], [], ["K-1", "K-2", "K-3"], []),
 "corrections of 7,000.00": ([("100", "19.00"), ("0", "0")], "19.00", "0", "3000.00", "3019.00", ["S-1"], [], [], []),
}


def hand_view(result):
    a = lambda m: m["amount"]
    return ([(a(r["base"]), a(r["tax"])) for r in result["rates"]],
            *(a(result[f]) for f in ("output_tax", "input_tax", "corrections", "payable")),
            *(result[f] for f in ("reported", "left_out", "debts_relieved", "debts_waiting")))
