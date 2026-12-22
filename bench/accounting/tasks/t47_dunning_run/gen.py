"""Input rows of t47 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it."""
import json


def call(m, inp):
    try:
        return json.loads(m.dunning_run(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def item(doc, due, amount, paid="0.00", last_level=0, last_dunned=None, blocked=False):
    return {"document": doc, "due_date": due, "amount": eur(amount), "paid": eur(paid), "last_level": last_level,
            "last_dunned": last_dunned, "blocked": blocked}


STD = [(1, 10, "0.00"), (2, 24, "5.00"), (3, 38, "15.00")]


def run(customer, tax_id, day, items, levels=STD, interval=14, minimum="10.00"):
    return {"customer": customer, "tax_id": tax_id, "run_date": day, "interval_days": interval, "min_amount": eur(minimum),
            "levels": [{"level": l, "days": d, "charge": eur(c)} for l, d, c in levels], "items": items}


DE = "DE811234567"

ROWS = [
 ("public example 1", [], run("C-1001", DE, "2026-03-31", [
     item("INV-2", "2026-02-28", "240.00", "40.00", 1, "2026-03-10"), item("INV-1", "2026-03-10", "500.00")])),
 ("public example 2", [], run("C-1002", "ATU63987412", "2026-04-15", [
     item("INV-7", "2026-03-01", "80.00", blocked=True), item("INV-8", "2026-04-10", "120.00")])),
]

R = "2026-05-15"

ROWS += [
 ("an item never dunned and 45 days overdue only gets level 1 (not 3), so no charge",
  ["R3", "R8"], run("C-2001", DE, R, [item("INV-10", "2026-03-31", "300.00")])),
 ("last dunned exactly 14 days ago: dunned again (and capped at level 2); 13 days ago: left off the notice",
  ["R3", "R4"], run("C-2002", "FR40303265045", R, [
     item("INV-11", "2026-04-01", "410.00", last_level=1, last_dunned="2026-05-01"),
     item("INV-12", "2026-04-01", "220.00", last_level=1, last_dunned="2026-05-02")])),
 ("the minimum applies to the open amount: 100.00 with 95.00 paid is left off, open exactly 10.00 is dunned, 9.99 is left off",
  ["R5", "R6"], run("C-2003", DE, R, [
     item("INV-13", "2026-04-20", "100.00", "95.00"), item("INV-14", "2026-04-20", "30.00", "20.00"),
     item("INV-15", "2026-04-20", "9.99")])),
 ("levels 1, 2 and 2 on one notice: notice level 2 and its charge 5.00 once (not 10.00)",
  ["R3", "R8"], run("C-2004", DE, R, [
     item("INV-16", "2026-04-01", "150.00"), item("INV-17", "2026-03-20", "275.50", "25.50", 1, "2026-04-20"),
     item("INV-18", "2026-04-10", "89.90", last_level=1, last_dunned="2026-04-25")])),
 ("oldest due date first; two items with the same due date keep the order of the extract (INV-22 before INV-21)",
  ["R7"], run("C-2005", "NL859300119B01", R, [
     item("INV-23", "2026-04-20", "60.00"), item("INV-22", "2026-04-05", "70.00"), item("INV-20", "2026-03-30", "80.00"),
     item("INV-21", "2026-04-05", "90.00")])),
 ("exactly 10 days overdue reaches level 1, 9 days does not",
  ["R2"], run("C-2006", DE, R, [item("INV-24", "2026-05-05", "500.00"), item("INV-25", "2026-05-06", "500.00")])),
 ("exactly 24 days reaches level 2; at 23 days an item last dunned at level 1 stays at 1 and is dunned again",
  ["R2", "R3"], run("C-2007", DE, R, [
     item("INV-26", "2026-04-21", "640.00", last_level=1, last_dunned="2026-04-30"),
     item("INV-27", "2026-04-22", "360.00", last_level=1, last_dunned="2026-04-30")])),
 ("leap year: 2028-02-20 to 2028-03-01 is 10 days (level 1); 2028-02-21 is only 9",
  ["R2", "R10"], run("C-2008", "DE298765432", "2028-03-01", [
     item("INV-28", "2028-02-20", "199.00"), item("INV-29", "2028-02-21", "199.00")])),
 ("an item at the highest level stays at 3 and is dunned again after the interval; charge 15.00",
  ["R3", "R4", "R8"], run("C-2009", DE, R, [item("INV-30", "2026-02-24", "1250.00", "250.00", 3, "2026-04-15")])),
 ("every item was dunned within the interval or is blocked: no notice, level 0 and 0.00",
  ["R4", "R5", "R9"], run("C-2010", "ATU63987412", R, [
     item("INV-31", "2026-02-01", "400.00", last_level=2, last_dunned="2026-05-08"),
     item("INV-32", "2026-01-15", "900.00", last_level=2, last_dunned="2026-03-01", blocked=True)])),
 ("a blocked item does not count for the notice level: the notice is level 1 without a charge",
  ["R5", "R8"], run("C-2011", DE, R, [
     item("INV-33", "2026-01-15", "900.00", last_level=2, last_dunned="2026-03-01", blocked=True),
     item("INV-34", "2026-04-25", "45.00")])),
 ("an item due on the run date and one not yet due are not dunned; the one 12 days overdue is",
  ["R2", "R9"], run("C-2012", DE, R, [
     item("INV-35", "2026-05-15", "700.00"), item("INV-36", "2026-05-30", "700.00"), item("INV-37", "2026-05-03", "70.00")])),
 ("a procedure with four levels and other charges: the notice takes the charge of level 3 (25.00), the top item's level",
  ["R3", "R8"], run("C-2013", "FR40303265045", R, [
     item("INV-38", "2026-02-02", "310.00", last_level=2, last_dunned="2026-04-20"),
     item("INV-39", "2026-04-28", "95.00")],
     levels=[(1, 7, "2.50"), (2, 21, "10.00"), (3, 42, "25.00"), (4, 63, "40.00")], interval=10, minimum="5.00")),
 ("a full run: blocked, below the minimum, within the interval, capped and re-dunned items, out of due-date order",
  ["R2", "R3", "R4", "R5", "R6", "R7", "R8"], run("C-2014", "NL859300119B01", "2026-06-30", [
     item("INV-40", "2026-06-15", "1200.00"),
     item("INV-41", "2026-04-30", "560.00", "60.00", 1, "2026-06-10"),
     item("INV-42", "2026-05-20", "88.00", last_level=1, last_dunned="2026-06-20"),
     item("INV-43", "2026-03-31", "2300.00", last_level=2, last_dunned="2026-05-31"),
     item("INV-44", "2026-05-31", "15.00", "6.00"),
     item("INV-45", "2026-04-30", "730.00", blocked=True),
     item("INV-46", "2026-06-25", "40.00"),
     item("INV-47", "2026-04-30", "125.00", last_level=2, last_dunned="2026-06-16")])),
]
