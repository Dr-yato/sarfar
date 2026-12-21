"""Input rows of t44 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it."""
import json


def call(m, inp):
    try:
        return json.loads(m.net_intercompany(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


NAMES = {"DE10": "Alpha Maschinenbau GmbH", "FR20": "Beta Composants SAS", "NL30": "Gamma Distributie BV",
         "IT40": "Delta Ricambi SpA", "ES50": "Epsilon Servicios SL", "GT00": "Group Treasury", "AT60": "Zeta Handel GmbH"}


def parts(*codes):
    return [{"company": c, "name": NAMES[c]} for c in codes]


def ic(number, creditor, debtor, due, amount, paid="0.00", disputed=False):
    return {"item_number": number, "creditor": creditor, "debtor": debtor, "due_date": due,
            "amount": eur(amount), "paid": eur(paid), "disputed": disputed}


def netting(day, participants, items, centre="GT00"):
    return {"settlement_date": day, "netting_centre": centre, "participants": participants, "items": items}


FOUR = parts("DE10", "FR20", "NL30", "GT00")
JUN = "2026-06-30"

ROWS = [
 ("public example 1", [], netting(JUN, FOUR, [
     ic("IC-1001", "DE10", "FR20", "2026-06-15", "50000.00"),
     ic("IC-1002", "FR20", "NL30", "2026-06-20", "30000.00"),
     ic("IC-1003", "NL30", "DE10", "2026-06-25", "10000.00")])),
 ("public example 2", [], netting("2026-07-31", parts("DE10", "FR20", "GT00"), [
     ic("IC-2001", "DE10", "FR20", "2026-07-10", "12000.00", "2000.00"),
     ic("IC-2002", "FR20", "DE10", "2026-08-15", "4500.00"),
     ic("IC-2003", "FR20", "DE10", "2026-07-28", "1500.00")])),

 ("an item due on the settlement date is netted; one due the next day waits",
  ["R1", "R6"], netting(JUN, FOUR, [
     ic("IC-1", "DE10", "FR20", "2026-06-30", "8000.00"),
     ic("IC-2", "DE10", "NL30", "2026-07-01", "3000.00")])),
 ("an item paid in full outside the netting is not netted and not counted; a part-paid one nets its open part",
  ["R2", "R9"], netting(JUN, FOUR, [
     ic("IC-3", "FR20", "DE10", "2026-06-05", "7500.00", "7500.00"),
     ic("IC-4", "FR20", "NL30", "2026-06-12", "7500.00", "2499.99")])),
 ("a credit note lowers what the debtor owes (tempting: add it as a payable of the creditor)",
  ["R3"], netting(JUN, FOUR, [
     ic("IC-5", "NL30", "FR20", "2026-06-10", "20000.00"),
     ic("IC-6", "NL30", "FR20", "2026-06-18", "-2500.00")])),
 ("credit notes larger than the invoices between two companies turn the direction of the payment",
  ["R3", "R7"], netting(JUN, FOUR, [
     ic("IC-7", "DE10", "NL30", "2026-06-01", "1000.00"),
     ic("IC-8", "DE10", "NL30", "2026-06-02", "-1800.00")])),
 ("an item in dispute is left out of the netting and the count",
  ["R4", "R9"], netting(JUN, FOUR, [
     ic("IC-9", "FR20", "DE10", "2026-06-11", "6400.00", disputed=True),
     ic("IC-10", "DE10", "FR20", "2026-06-12", "900.00")])),
 ("items with a company outside the netting, on either side, are settled outside it",
  ["R5"], netting(JUN, FOUR, [
     ic("IC-11", "DE10", "AT60", "2026-06-11", "5000.00"),
     ic("IC-12", "AT60", "FR20", "2026-06-12", "4000.00"),
     ic("IC-13", "NL30", "DE10", "2026-06-13", "1200.00")])),
 ("the netting centre's own fee invoice: the debtor pays the centre, and the centre makes no payment to itself",
  ["R6", "R7", "R8"], netting(JUN, FOUR, [
     ic("IC-14", "GT00", "DE10", "2026-06-30", "1500.00"),
     ic("IC-15", "GT00", "FR20", "2026-06-30", "900.00"),
     ic("IC-16", "DE10", "FR20", "2026-06-20", "400.00")])),
 ("a company whose receivables and payables cancel has a zero position and no payment; a company with no items is listed with zeros",
  ["R6", "R7"], netting(JUN, parts("DE10", "FR20", "NL30", "IT40", "GT00"), [
     ic("IC-17", "DE10", "FR20", "2026-06-03", "2750.00"),
     ic("IC-18", "FR20", "NL30", "2026-06-04", "2750.00")])),
 ("positions and payments in order of company code, payers and payees mixed, whatever the order of the participants",
  ["R6", "R8"], netting(JUN, parts("NL30", "GT00", "IT40", "DE10", "ES50", "FR20"), [
     ic("IC-19", "NL30", "ES50", "2026-06-08", "3100.00"),
     ic("IC-20", "IT40", "DE10", "2026-06-09", "800.00"),
     ic("IC-21", "FR20", "IT40", "2026-06-10", "450.00"),
     ic("IC-22", "DE10", "NL30", "2026-06-11", "1000.00")])),
 ("invoices both ways between two companies are netted to one payment",
  ["R6", "R7"], netting(JUN, FOUR, [
     ic("IC-23", "DE10", "FR20", "2026-06-02", "18450.75"),
     ic("IC-24", "FR20", "DE10", "2026-06-16", "19000.00"),
     ic("IC-25", "DE10", "FR20", "2026-06-29", "320.10")])),
 ("everything waits for next month: all positions zero, no payments, nothing netted",
  ["R1", "R6", "R9"], netting(JUN, FOUR, [
     ic("IC-26", "DE10", "FR20", "2026-07-15", "5000.00"),
     ic("IC-27", "NL30", "DE10", "2026-07-02", "250.00")])),
 ("leap February: items due on 29 February 2028 are netted at the February settlement",
  ["R1"], netting("2028-02-29", FOUR, [
     ic("IC-28", "NL30", "FR20", "2028-02-29", "640.00"),
     ic("IC-29", "FR20", "NL30", "2028-03-01", "640.00")])),
 ("a company that owes only the centre pays it; the centre also owes one company: paid in and paid out differ",
  ["R6", "R7", "R8"], netting(JUN, FOUR, [
     ic("IC-30", "GT00", "NL30", "2026-06-15", "2200.00"),
     ic("IC-31", "FR20", "GT00", "2026-06-16", "700.00"),
     ic("IC-32", "DE10", "FR20", "2026-06-17", "100.00")])),
 ("a month with every case: part payments, a credit note, a dispute, an outsider, a late item and the centre's fee",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9"], netting(JUN, parts("DE10", "FR20", "NL30", "IT40", "ES50", "GT00"), [
     ic("IC-40", "DE10", "FR20", "2026-06-05", "45210.40", "10000.00"),
     ic("IC-41", "FR20", "IT40", "2026-06-09", "12800.00"),
     ic("IC-42", "IT40", "DE10", "2026-06-12", "-640.00"),
     ic("IC-43", "IT40", "DE10", "2026-06-12", "8320.55"),
     ic("IC-44", "NL30", "ES50", "2026-06-30", "15000.00", "15000.00"),
     ic("IC-45", "ES50", "NL30", "2026-06-20", "3999.90", disputed=True),
     ic("IC-46", "ES50", "AT60", "2026-06-21", "7000.00"),
     ic("IC-47", "NL30", "FR20", "2026-07-01", "2500.00"),
     ic("IC-48", "GT00", "IT40", "2026-06-30", "1250.00"),
     ic("IC-49", "ES50", "FR20", "2026-06-25", "4180.25", "180.25")])),
]
