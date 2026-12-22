"""Input rows of t45 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it."""
import json


def call(m, inp):
    try:
        return json.loads(m.value_stock(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def gr(doc, posted, qty, amount):
    return {"doc": doc, "kind": "receipt", "posted": posted, "quantity": qty, "amount": eur(amount), "receipt": None}


def gi(doc, posted, qty):
    return {"doc": doc, "kind": "issue", "posted": posted, "quantity": qty, "amount": None, "receipt": None}


def iv(doc, posted, qty, amount, receipt):
    return {"doc": doc, "kind": "invoice", "posted": posted, "quantity": qty, "amount": eur(amount), "receipt": receipt}


def month(material, qty, value, movements):
    return {"material": material, "opening_quantity": qty, "opening_value": eur(value), "movements": movements}


ROWS = [
 ("public example 1", [], month("RM-100", 100, "1000.00", [
     gr("GR-1", "2026-03-02", 50, "500.00"), gi("GI-1", "2026-03-09", 60), iv("IV-1", "2026-03-12", 50, "550.00", "GR-1")])),
 ("public example 2", [], month("RM-200", 10, "45.00", [
     gi("GI-7", "2026-04-01", 10), gr("GR-8", "2026-04-03", 20, "100.00"), gi("GI-9", "2026-04-06", 3)])),
 ("issues at value x units / stock, not at a rounded price: 100.00 x 3/7 = 42.86 (14.29 x 3 = 42.87 leaves a cent behind)",
  ["R3", "R10"], month("RM-301", 7, "100.00", [gi("GI-1", "2026-05-04", 3), gi("GI-2", "2026-05-11", 4)])),
 ("invoice after 70 of 100 received units were issued: 30/100 of the 60.00 difference to stock (18.00), 42.00 to price differences",
  ["R4", "R5"], month("RM-302", 0, "0.00", [
     gr("GR-1", "2026-05-02", 100, "1000.00"), gi("GI-1", "2026-05-05", 70), iv("IV-1", "2026-05-10", 100, "1060.00", "GR-1")])),
 ("a credit difference of -0.45 x 5/10 = -0.225 goes to stock as -0.23 (away from zero), the rest -0.22 to price differences",
  ["R5", "R6", "R10"], month("RM-303", 0, "0.00", [
     gr("GR-5", "2026-06-01", 10, "50.00"), gi("GI-5", "2026-06-02", 5), iv("IV-5", "2026-06-08", 10, "49.55", "GR-5")])),
 ("an invoice entered after an issue but posted before it is processed first: all 40.00 to stock, and the issue is valued at the new average",
  ["R1", "R4", "R3"], month("RM-304", 10, "100.00", [
     gr("GR-1", "2026-03-02", 40, "400.00"), gi("GI-1", "2026-03-20", 30), iv("IV-1", "2026-03-10", 40, "440.00", "GR-1")])),
 ("an issue of 16 units with 15 in stock rejects the month", ["R7"], month("RM-305", 5, "50.00", [
     gr("GR-1", "2026-03-03", 10, "100.00"), gi("GI-1", "2026-03-05", 16)])),
 ("by posting date the issue comes before the receipt that is listed first, so 8 units are issued from 5: reject",
  ["R1", "R7"], month("RM-306", 5, "50.00", [gr("GR-1", "2026-03-10", 20, "200.00"), gi("GI-1", "2026-03-04", 8)])),
 ("the whole stock is issued (allowed, no average price); the invoice then finds an empty stock and all 12.50 goes to price differences",
  ["R3", "R5", "R8", "R9"], month("RM-307", 0, "0.00", [
     gr("GR-3", "2026-07-02", 25, "250.00"), gi("GI-3", "2026-07-03", 25), iv("IV-3", "2026-07-09", 25, "262.50", "GR-3")])),
 ("average 101.00 / 8 = 12.625 shows as 12.63, and an issue of one unit is 12.63 (half-even gives 12.62)",
  ["R3", "R9", "R10"], month("RM-308", 4, "50.00", [gr("GR-1", "2026-08-03", 4, "51.00"), gi("GI-1", "2026-08-04", 1)])),
 ("the receipt's own units were partly issued, but the stock (70) still holds at least the 50 received: the whole difference goes to stock",
  ["R4"], month("RM-309", 0, "0.00", [
     gr("GR-1", "2026-03-02", 50, "500.00"), gi("GI-1", "2026-03-04", 40), gr("GR-2", "2026-03-06", 60, "660.00"),
     iv("IV-1", "2026-03-09", 50, "520.00", "GR-1")])),
 ("same posting date keeps the order of the document (an issue before a receipt on one day, a receipt before an issue on another), after the earlier receipt listed last is moved first",
  ["R1", "R2", "R3"], month("RM-310", 10, "100.00", [
     gi("GI-1", "2026-03-05", 5), gr("GR-1", "2026-03-05", 10, "150.00"), gr("GR-2", "2026-03-08", 10, "120.00"),
     gi("GI-2", "2026-03-08", 12), gr("GR-0", "2026-03-01", 5, "40.00")])),
 ("an invoice below the receipt value with the stock all there lowers the stock value by 15.00; the next issue uses the lower average",
  ["R4", "R6"], month("RM-311", 20, "200.00", [
     gr("GR-1", "2026-03-02", 30, "330.00"), iv("IV-1", "2026-03-05", 30, "315.00", "GR-1"), gi("GI-1", "2026-03-07", 25)])),
 ("two invoices with shares: -5.00 x 5/10 and 30.00 x 5/40; the price difference total keeps the signs (-2.50 + 26.25)",
  ["R5", "R6", "R11"], month("RM-312", 0, "0.00", [
     gr("GR-1", "2026-03-01", 40, "200.00"), gr("GR-2", "2026-03-02", 10, "80.00"), gi("GI-1", "2026-03-03", 45),
     iv("IV-2", "2026-03-04", 10, "75.00", "GR-2"), iv("IV-1", "2026-03-05", 40, "230.00", "GR-1")])),
 ("share of 0.20 x 1/8 = 0.025 goes to stock as 0.03 (half-even gives 0.02), 0.17 to price differences",
  ["R5", "R10"], month("RM-313", 0, "0.00", [
     gr("GR-9", "2026-09-01", 8, "20.00"), gi("GI-9", "2026-09-02", 7), iv("IV-9", "2026-09-03", 8, "20.20", "GR-9")])),
 ("an invoice equal to the receipt value changes nothing but is still listed with 0.00",
  ["R2", "R4"], month("RM-314", 3, "31.50", [gr("GR-4", "2026-10-01", 6, "60.00"), iv("IV-4", "2026-10-15", 6, "60.00", "GR-4")])),
 ("a full month: a late invoice posted between two issues takes a 50/80 share, and later issues use the new average",
  ["R1", "R3", "R4", "R5", "R11"], month("RM-315", 120, "1474.80", [
     gr("GR-11", "2026-03-02", 80, "1000.00"), gi("GI-11", "2026-03-04", 150), gi("GI-12", "2026-03-12", 30),
     gr("GR-12", "2026-03-20", 100, "1310.00"), gi("GI-13", "2026-03-25", 33), iv("IV-11", "2026-03-08", 80, "1036.00", "GR-11")])),
]
