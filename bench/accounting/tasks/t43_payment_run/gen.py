"""Input rows of t43 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it."""
import json


def call(m, inp):
    try:
        return json.loads(m.propose_payments(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def sup(sid, name, iban):
    return {"supplier_id": sid, "name": name, "iban": iban}


def item(sid, number, amount, due, until=None, pct="0", blocked=False):
    return {"supplier_id": sid, "document_number": number, "amount": eur(amount), "due_date": due,
            "discount_until": until, "discount_pct": pct, "blocked": blocked}


def run(day, nxt, suppliers, items):
    return {"run_date": day, "next_run_date": nxt, "suppliers": suppliers, "open_items": items}


NORD = sup("70010", "Nordwerk GmbH", "DE89370400440532013000")
CARTA = sup("70020", "Carta Uffici SRL", "IT60X0542811101000000123456")
LEF = sup("70030", "Bureau Lefevre SARL", "FR1420041010050500013M02606")
HOLL = sup("70040", "Van Dijk Logistiek BV", "NL91ABNA0417164300")
BRIT = sup("70050", "Harbour Supplies Ltd", "GB29NWBK60161331926819")
ALL = [NORD, CARTA, LEF, HOLL, BRIT]

# Runs on Mondays and Thursdays.
MON, THU = "2026-05-04", "2026-05-07"

ROWS = [
 ("public example 1", [], run(MON, THU, [NORD], [
     item("70010", "5100231", "1200.00", "2026-05-06"),
     item("70010", "5100240", "800.00", "2026-05-29", "2026-05-05", "2"),
     item("70010", "5100244", "450.00", "2026-05-20")])),
 ("public example 2", [], run(THU, "2026-05-11", [CARTA, LEF], [
     item("70020", "9100", "300.00", "2026-05-08"),
     item("70020", "9105", "-50.00", "2026-05-02"),
     item("70030", "6620", "500.00", "2026-06-06", "2026-05-17", "3")])),

 ("due on the next run date: it can still be paid on time then, so it waits; due the day before: paid now (boundary of the waiting rule)",
  ["R1"], run(MON, THU, ALL, [
     item("70010", "A-1", "640.00", "2026-05-07"),
     item("70010", "A-2", "310.00", "2026-05-06")])),
 ("discount ending on the next run date waits for it; one ending the day before is taken now (boundary of the waiting rule)",
  ["R2", "R4"], run(MON, THU, ALL, [
     item("70020", "B-1", "1000.00", "2026-06-03", "2026-05-07", "2"),
     item("70020", "B-2", "1000.00", "2026-06-03", "2026-05-06", "2")])),
 ("discount ending on the run date itself is still taken",
  ["R2", "R4"], run(MON, THU, ALL, [
     item("70030", "C-1", "2500.00", "2026-05-25", "2026-05-04", "3")])),
 ("a discount that ended yesterday is lost: the invoice is not due before the next run, so it waits (tempting: pay it now)",
  ["R3"], run(MON, THU, ALL, [
     item("70030", "C-2", "780.00", "2026-05-31", "2026-05-03", "2"),
     item("70030", "C-3", "90.00", "2026-05-05")])),
 ("an overdue invoice whose discount has passed is paid in full",
  ["R1", "R3"], run(MON, THU, ALL, [
     item("70040", "D-1", "1500.00", "2026-04-30", "2026-04-16", "2")])),
 ("the discount is rounded per invoice: 2% of 100.25 = 2.005 -> 2.01, twice 4.02 (tempting: 2% of the payment, 4.01; banker's 2.00)",
  ["R4"], run(MON, THU, ALL, [
     item("70010", "E-1", "100.25", "2026-05-30", "2026-05-05", "2"),
     item("70010", "E-2", "100.25", "2026-05-30", "2026-05-06", "2")])),
 ("a 1.5% discount on 1,234.50 is 18.5175 -> 18.52",
  ["R4"], run(MON, THU, ALL, [
     item("70050", "F-1", "1234.50", "2026-06-01", "2026-05-05", "1.5")])),
 ("a credit note not due for weeks is still netted against the invoice paid now",
  ["R5"], run(MON, THU, ALL, [
     item("70020", "G-1", "420.00", "2026-05-05"),
     item("70020", "G-2", "-120.00", "2026-06-15")])),
 ("credit notes larger than the invoices due: no payment to that supplier, its items stay open; the other supplier is paid",
  ["R5", "R6"], run(MON, THU, ALL, [
     item("70040", "H-1", "200.00", "2026-05-05"),
     item("70040", "H-2", "-350.00", "2026-04-20"),
     item("70010", "H-3", "75.00", "2026-05-06")])),
 ("a credit note that exactly cancels the invoice due: nothing to pay, so no payment of 0.00",
  ["R6"], run(MON, THU, ALL, [
     item("70030", "I-1", "260.00", "2026-05-06"),
     item("70030", "I-2", "-260.00", "2026-05-01")])),
 ("a supplier with only invoices that wait and a credit note: the credit note is not paid out",
  ["R5", "R6"], run(MON, THU, ALL, [
     item("70050", "J-1", "900.00", "2026-05-28"),
     item("70050", "J-2", "-100.00", "2026-05-02")])),
 ("a blocked invoice is not paid and a blocked credit note is not netted",
  ["R7"], run(MON, THU, ALL, [
     item("70010", "K-1", "500.00", "2026-05-01", blocked=True),
     item("70010", "K-2", "300.00", "2026-05-05"),
     item("70010", "K-3", "-80.00", "2026-05-01", blocked=True),
     item("70010", "K-4", "-20.00", "2026-05-02")])),
 ("payments in order of supplier number; items keep the order of the open-item list, credit notes among them; accounts masked",
  ["R8", "R9"], run(MON, THU, [BRIT, LEF, NORD], [
     item("70050", "L-1", "120.00", "2026-05-05"),
     item("70030", "L-2", "-15.00", "2026-04-28"),
     item("70010", "L-3", "60.00", "2026-05-01"),
     item("70030", "L-4", "45.00", "2026-05-06"),
     item("70030", "L-5", "210.00", "2026-05-20", "2026-05-05", "2")])),
 ("nothing to pay in this run: no payments and totals of 0.00",
  ["R1", "R6"], run(MON, THU, ALL, [
     item("70010", "M-1", "300.00", "2026-05-12"),
     item("70020", "M-2", "-40.00", "2026-05-01")])),
 ("a Thursday run before a long weekend (next run Tuesday): an invoice due on Monday is paid now, a discount ending on Monday is taken now",
  ["R1", "R2", "R4"], run("2026-05-21", "2026-05-26", ALL, [
     item("70040", "N-1", "333.33", "2026-05-25"),
     item("70040", "N-2", "2045.75", "2026-06-20", "2026-05-25", "3"),
     item("70040", "N-3", "150.00", "2026-05-26")])),
 ("a full run over four suppliers with discounts, credits, a block and waiting items",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8"], run(MON, THU, ALL, [
     item("70020", "P-1", "1500.00", "2026-05-03"),
     item("70010", "P-2", "2210.45", "2026-05-31", "2026-05-06", "2"),
     item("70020", "P-3", "-500.00", "2026-05-15"),
     item("70040", "P-4", "99.99", "2026-05-04", blocked=True),
     item("70010", "P-5", "460.10", "2026-05-31", "2026-05-08", "2"),
     item("70030", "P-6", "75.00", "2026-05-06"),
     item("70030", "P-7", "-90.00", "2026-04-30"),
     item("70050", "P-8", "640.35", "2026-05-29", "2026-05-01", "3"),
     item("70050", "P-9", "18.40", "2026-05-02")])),
]
