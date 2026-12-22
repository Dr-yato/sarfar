"""Input rows of t41 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it."""
import json


def call(m, inp):
    try:
        return json.loads(m.accrue_uninvoiced(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def rc(day, qty):
    return {"received": day, "quantity": qty}


def inv(number, day, qty, amount, final=False):
    return {"invoice_number": number, "posted": day, "quantity": qty, "amount": eur(amount), "final_invoice": final}


def line(po, no, account, price, unit, receipts, invoices=()):
    return {"po_number": po, "line_no": no, "expense_account": account, "price": eur(price), "price_unit": unit,
            "receipts": list(receipts), "invoices": list(invoices)}


def req(end, lines, account="2190"):
    return {"period_end": end, "accrual_account": account, "po_lines": lines}


ROWS = [
 ("public example 1", [], req("2026-03-31", [
     line("4500001", 10, "5400", "12.35", 100, [rc("2026-03-10", 400)], [inv("INV-881", "2026-03-20", 200, "24.70")]),
     line("4500002", 10, "6300", "950.00", 1, [rc("2026-03-31", 3)])])),
 ("public example 2", [], req("2026-06-30", [
     line("4500107", 20, "5400", "3.20", 1, [rc("2026-06-05", 100), rc("2026-07-02", 40)],
          [inv("INV-77", "2026-06-25", 60, "192.00")]),
     line("4500111", 10, "5400", "45.00", 10, [rc("2026-06-15", 30)], [inv("INV-90", "2026-06-30", 30, "135.00")])])),

 ("an invoice posted on 3 April for March goods is still accrued at the March close (tempting: count every invoice in the system)",
  ["R1", "R4"], req("2026-03-31", [
     line("4500210", 10, "5400", "18.00", 1, [rc("2026-03-28", 50)], [inv("INV-1201", "2026-04-03", 50, "900.00")])])),
 ("receipt and invoice dated exactly on the last day count; a receipt dated the next day does not",
  ["R1", "R4"], req("2026-09-30", [
     line("4500300", 10, "5400", "2.50", 1, [rc("2026-09-30", 80), rc("2026-10-01", 20)],
          [inv("INV-30", "2026-09-30", 30, "75.00")]),
     line("4500301", 20, "6300", "120.00", 1, [rc("2026-10-01", 2)])])),
 ("a final invoice for less than was received ends the accrual for the line (tempting: accrue the 15 pieces still uninvoiced)",
  ["R5"], req("2026-05-31", [
     line("4500410", 10, "5400", "40.00", 1, [rc("2026-05-04", 100)],
          [inv("INV-411", "2026-05-15", 60, "2400.00"), inv("INV-415", "2026-05-29", 25, "1000.00", True)]),
     line("4500411", 10, "5400", "9.90", 1, [rc("2026-05-20", 10)])])),
 ("a final invoice posted after the period end does not count yet: the line is accrued as usual",
  ["R1", "R5"], req("2026-05-31", [
     line("4500420", 10, "6200", "75.00", 1, [rc("2026-05-12", 8)],
          [inv("INV-501", "2026-05-20", 5, "375.00"), inv("INV-502", "2026-06-02", 2, "150.00", True)])])),
 ("a line invoiced ahead of delivery gives nothing and does not reduce another line on the same account (tempting: net per account)",
  ["R3", "R7"], req("2026-04-30", [
     line("4500500", 10, "5400", "10.00", 1, [rc("2026-04-02", 20)], [inv("INV-600", "2026-04-10", 50, "500.00")]),
     line("4500501", 10, "5400", "25.00", 1, [rc("2026-04-22", 12)])])),
 ("a return to the supplier is a negative receipt and lowers the quantity to accrue",
  ["R2", "R3"], req("2026-07-31", [
     line("4500600", 10, "5400", "6.40", 1, [rc("2026-07-03", 500), rc("2026-07-10", -120)],
          [inv("INV-700", "2026-07-15", 300, "1920.00")])])),
 ("a credit note for 30 pieces is a negative invoice and raises the quantity to accrue again",
  ["R2", "R3"], req("2026-07-31", [
     line("4500610", 10, "5400", "6.40", 1, [rc("2026-07-03", 200)],
          [inv("INV-701", "2026-07-08", 200, "1280.00"), inv("CN-702", "2026-07-21", -30, "-192.00")])])),
 ("price 12.35 per 100: 50 uninvoiced pieces are worth 6.175 -> 6.18, valued on the difference (tempting: 12.35 - 6.18 = 6.17)",
  ["R6"], req("2026-08-31", [
     line("4500700", 10, "5400", "12.35", 100, [rc("2026-08-11", 100)], [inv("INV-801", "2026-08-25", 50, "6.18")])])),
 ("half a cent rounds up: 5 pieces at 8.45 per 10 = 4.225 -> 4.23 (banker's rounding gives 4.22)",
  ["R6"], req("2026-08-31", [
     line("4500710", 10, "5400", "8.45", 10, [rc("2026-08-14", 5)])])),
 ("two lines on one account each round on their own: 4.23 + 4.23 = 8.46 (tempting: round the account total, 8.45)",
  ["R6", "R7"], req("2026-08-31", [
     line("4500720", 10, "5400", "8.45", 10, [rc("2026-08-14", 5)]),
     line("4500721", 30, "5400", "8.45", 10, [rc("2026-08-19", 7)], [inv("INV-90", "2026-08-30", 2, "1.69")])])),
 ("an invoice at a higher price than the order: the open quantity is still valued at the order price",
  ["R6"], req("2026-10-31", [
     line("4500800", 10, "5400", "14.00", 1, [rc("2026-10-06", 40)], [inv("INV-1001", "2026-10-20", 25, "375.00")])])),
 ("expense accounts come in order of account number, whatever the order of the lines; the accrual account comes last",
  ["R7"], req("2026-11-30", [
     line("4500900", 10, "6800", "300.00", 1, [rc("2026-11-03", 1)]),
     line("4500901", 10, "5400", "1.10", 1, [rc("2026-11-04", 90)]),
     line("4500902", 20, "6300", "850.00", 1, [rc("2026-11-25", 2)]),
     line("4500903", 10, "5400", "4.00", 1, [rc("2026-11-26", 10)])], account="1790")),
 ("year end: the accrual is dated 31 December and the reversal 1 January of the next year",
  ["R8"], req("2026-12-31", [
     line("4501000", 10, "6300", "1100.00", 1, [rc("2026-12-18", 3)], [inv("INV-1203", "2026-12-22", 1, "1100.00")])])),
 ("leap February: period end 2028-02-29, reversal 2028-03-01",
  ["R8"], req("2028-02-29", [
     line("4501100", 10, "5400", "3.33", 1, [rc("2028-02-29", 9)])])),
 ("nothing to accrue anywhere: no accrued lines and both entries without lines, still dated",
  ["R3", "R9"], req("2026-06-30", [
     line("4501200", 10, "5400", "20.00", 1, [rc("2026-06-03", 10)], [inv("INV-1", "2026-06-10", 10, "200.00")]),
     line("4501201", 10, "5400", "20.00", 1, [rc("2026-07-01", 10)])])),
 ("a fuller close: returns, a credit note, a final invoice, a later invoice and a price unit, over three accounts",
  ["R1", "R2", "R3", "R5", "R6", "R7"], req("2026-09-30", [
     line("4501300", 10, "5400", "12.35", 100, [rc("2026-09-02", 1000), rc("2026-09-09", -150)],
          [inv("INV-2001", "2026-09-12", 500, "61.75")]),
     line("4501300", 20, "5400", "7.15", 100, [rc("2026-09-15", 330)], [inv("INV-2002", "2026-10-02", 330, "23.60")]),
     line("4501301", 10, "6300", "640.00", 1, [rc("2026-09-30", 4)],
          [inv("INV-2003", "2026-09-30", 3, "1920.00", True)]),
     line("4501302", 10, "6100", "49.99", 1, [rc("2026-09-19", 6)],
          [inv("INV-2004", "2026-09-22", 6, "299.94"), inv("CN-2005", "2026-09-28", -2, "-99.98")]),
     line("4501303", 10, "6100", "15.00", 1, [rc("2026-10-01", 5)])])),
]
