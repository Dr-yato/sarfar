"""Input rows of t48 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it.
A line is (description, tax code, quantity, unit price, price includes tax)."""
import json


def call(m, inp):
    try:
        return json.loads(m.invoice_tax(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def code(c, kind, rate, start, end=None):
    return {"code": c, "kind": kind, "rate": rate, "valid_from": start, "valid_to": end}


def invoice(number, supplier, issued, delivered, table, items):
    return {"invoice_number": number, "supplier": supplier, "invoice_date": issued, "delivery_date": delivered,
            "tax_codes": table,
            "items": [{"description": d, "tax_code": c, "quantity": q, "unit_price": eur(p), "price_includes_tax": g}
                      for d, c, q, p, g in items]}


V19 = [code("V19", "standard", "19", "2007-01-01", "2020-06-30"), code("V19", "standard", "16", "2020-07-01", "2020-12-31"),
       code("V19", "standard", "19", "2021-01-01")]
V7 = [code("V7", "reduced", "7", "2007-01-01", "2020-06-30"), code("V7", "reduced", "5", "2020-07-01", "2020-12-31"),
      code("V7", "reduced", "7", "2021-01-01")]
EX0 = [code("EX0", "exempt", "0", "2007-01-01")]
RC19 = [code("RC19", "reverse_charge", "19", "2021-01-01")]
RC7 = [code("RC7", "reverse_charge", "7", "2021-01-01")]
DE = V19 + V7 + EX0

ROWS = [
 ("public example 1", [], invoice("ER-2026-0311", "Bürobedarf Klein", "2026-03-12", "2026-03-10", V19 + V7,
     [("copy paper", "V19", 10, "4.20", False), ("reference books", "V7", 2, "12.50", False), ("desk lamp", "V19", 1, "11.90", True)])),
 ("public example 2", [], invoice("AT-5521", "Maschinenbau Huber GmbH", "2026-05-04", "2026-04-30", RC19 + EX0,
     [("spare parts", "RC19", 3, "150.00", False), ("transport insurance", "EX0", 1, "25.00", False)])),
 ("tax once per code on the net total: 8.97 x 19% = 1.70; per line it would be 3 x 0.57 = 1.71",
  ["R6", "R7"], invoice("ER-101", "Elektro Maier", "2026-02-03", "2026-02-02", DE,
     [("USB cable", "V19", 1, "2.99", False), ("adapter", "V19", 1, "2.99", False), ("cable ties", "V19", 1, "2.99", False)])),
 ("tax taken out of the gross total once per code: 29.97 holds 4.79; per line it would be 3 x 1.60 = 4.80, base 25.17",
  ["R6", "R8"], invoice("TS-88", "Tankstelle Ost", "2026-06-15", "2026-06-15", DE,
     [("car wash", "V19", 1, "9.99", True), ("car wash", "V19", 1, "9.99", True), ("car wash", "V19", 1, "9.99", True)])),
 ("half a cent rounds up: 1.50 x 7% = 0.105 -> 0.11 (banker's rounding gives 0.10)",
  ["R7"], invoice("ER-102", "Buchhandlung Roth", "2026-01-20", "2026-01-19", DE,
     [("booklet", "V7", 1, "1.50", False), ("shelf", "V19", 1, "10.00", False)])),
 ("net-priced and gross-priced lines on one code are rounded apart: 3.51 + 6.79 = 10.30 (one rounding over both gives 10.29)",
  ["R6", "R7", "R8"], invoice("ER-103", "Werkstatt Lorenz", "2026-09-08", "2026-09-07", DE,
     [("brake fluid", "V19", 3, "6.15", False), ("fuel receipt", "V19", 1, "42.50", True)])),
 ("delivered 31 Dec 2020, invoiced 4 Jan 2021: the 16% and 5% in force on the delivery date apply, the last day included",
  ["R2", "R3"], invoice("ER-2021-004", "Großhandel Berg", "2021-01-04", "2020-12-31", DE,
     [("office chairs", "V19", 2, "50.00", False), ("calendars", "V7", 4, "10.00", False)])),
 ("delivered 30 June 2020, invoiced 3 July 2020: still the old 19% and 7%",
  ["R2", "R3"], invoice("ER-2020-0703", "Großhandel Berg", "2020-07-03", "2020-06-30", DE,
     [("monitor", "V19", 1, "180.00", False), ("journals", "V7", 3, "8.50", False)])),
 ("delivered on 1 July 2020, the first day of the 16% rate: 11.60 gross holds 1.60 at 16% (not 1.85 at 19%)",
  ["R2", "R3", "R8"], invoice("TS-2020-17", "Tankstelle Ost", "2020-07-01", "2020-07-01", DE,
     [("windscreen fluid", "V19", 2, "5.80", True), ("map", "V7", 1, "10.50", True)])),
 ("a reverse-charge line keyed with its gross price holds no tax: base 238.00 + 61.50, tax 299.50 x 19% = 56.905 -> 56.91, not in the amount payable",
  ["R1", "R7", "R9", "R11"], invoice("NL-7781", "Van Dijk Techniek B.V.", "2026-04-10", "2026-04-08", RC19 + DE,
     [("pump", "RC19", 1, "238.00", True), ("service", "RC19", 1, "61.50", False)])),
 ("an exempt line keyed gross keeps its full amount as base; the standard gross line gives up 9.50",
  ["R1", "R8", "R9", "R11"], invoice("TS-91", "Autohaus Weber", "2026-08-21", "2026-08-20", DE,
     [("vehicle registration fee", "EX0", 1, "35.00", True), ("inspection", "V19", 1, "59.50", True)])),
 ("returned goods: negative quantities reduce the code, and a code with only a return of 1.50 at 7% has tax -0.11 (half away from zero)",
  ["R5", "R7", "R11"], invoice("ER-104", "Papier Schmidt", "2026-10-05", "2026-10-02", DE,
     [("toner", "V19", 5, "20.00", False), ("toner returned", "V19", -1, "20.00", False), ("brochure returned", "V7", -1, "1.50", False)])),
 ("a line with a tax code the table does not know rejects the invoice",
  ["R4"], invoice("ER-105", "Elektro Maier", "2026-02-10", "2026-02-09", DE,
     [("lamp", "V19", 1, "30.00", False), ("bulbs", "V16", 2, "4.00", False)])),
 ("a code whose only version ended before the delivery date rejects the invoice",
  ["R3", "R4"], invoice("ER-106", "Großhandel Berg", "2021-02-12", "2021-02-10", DE + [code("V5", "reduced", "5", "2020-07-01", "2020-12-31")],
     [("coffee", "V5", 2, "6.00", False)])),
 ("tax lines in the order the codes first appear on the invoice lines, not the order of the table",
  ["R10"], invoice("ER-107", "Kaufhaus Lenz", "2026-11-03", "2026-11-02", DE,
     [("tea", "V7", 2, "3.20", False), ("kettle", "V19", 1, "24.90", False), ("biscuits", "V7", 1, "2.10", False),
      ("deposit fee", "EX0", 1, "1.00", False)])),
 ("a code whose lines cancel out is still listed, with base 0.00 and tax 0.00",
  ["R5", "R10"], invoice("ER-108", "Möbel Kraus", "2026-07-14", "2026-07-13", DE,
     [("chair", "V19", 2, "15.00", False), ("chair returned", "V19", -2, "15.00", False), ("cookbook", "V7", 1, "19.80", False)])),
 ("two reverse-charge codes: each declared at its own rate (61.50 x 7% = 4.305 -> 4.31), nothing charged by the supplier",
  ["R1", "R6", "R7", "R11"], invoice("FR-2209", "Librairie Martin SARL", "2026-03-30", "2026-03-27", RC19 + RC7 + DE,
     [("books", "RC7", 3, "20.50", False), ("display stand", "RC19", 1, "119.00", True), ("posters", "RC19", 2, "7.25", False)])),
 ("a full invoice of the second half of 2020: 16% and 5%, net and gross lines, a return and an exempt fee",
  ["R2", "R5", "R6", "R8", "R9", "R10", "R11"], invoice("ER-2020-1188", "Bürobedarf Klein", "2020-11-30", "2020-11-27", DE,
     [("printer", "V19", 1, "249.00", False), ("paper", "V19", 6, "3.85", False), ("taxi receipt", "V19", 1, "23.20", True),
      ("dictionary", "V7", 1, "21.00", True), ("paper returned", "V19", -1, "3.85", False), ("postage", "EX0", 1, "4.95", True),
      ("magazines", "V7", 2, "4.15", False)])),
]
