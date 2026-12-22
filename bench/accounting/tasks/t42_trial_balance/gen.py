"""Input rows of t42 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it."""
import json


def call(m, inp):
    try:
        return json.loads(m.trial_balance(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def mon(cur, s):
    return {"amount": s, "currency": cur}


def ob(account, cur, s):
    return {"account": account, "balance": mon(cur, s)}


def je(number, day, lines, status="posted"):
    """lines: (account, side, currency, amount)"""
    return {"entry_number": number, "posting_date": day, "status": status,
            "lines": [{"account": a, "side": s, "amount": mon(c, x)} for a, s, c, x in lines]}


def tb(start, end, openings, entries):
    return {"period_start": start, "period_end": end, "opening_balances": openings, "entries": entries}


NOV = ("2026-11-01", "2026-11-30")
BASE = [ob("1200", "EUR", "10000.00"), ob("1210", "USD", "5000.00"), ob("3000", "EUR", "-10000.00"), ob("3000", "USD", "-5000.00")]

ROWS = [
 ("public example 1", [], tb(*NOV, BASE, [
     je("JE-1", "2026-11-05", [("6000", "D", "EUR", "1500.00"), ("1200", "C", "EUR", "1500.00")]),
     je("JE-2", "2026-11-20", [("1210", "D", "USD", "2000.00"), ("8000", "C", "USD", "2000.00")])])),
 ("public example 2", [], tb(*NOV, [ob("1220", "GBP", "800.00"), ob("3000", "GBP", "-800.00")], [
     je("JE-7", "2026-11-12", [("6100", "D", "GBP", "250.00"), ("1220", "C", "GBP", "245.00")])])),

 ("a parked entry that does not balance is a draft: no rejection, and it is not in the figures or the count (sits on the reading that parked entries are not checked)",
  ["R1", "R2", "R8"], tb(*NOV, BASE, [
     je("JE-10", "2026-11-03", [("6000", "D", "EUR", "120.00"), ("1200", "C", "EUR", "120.00")]),
     je("JE-11", "2026-11-04", [("6000", "D", "EUR", "999.00"), ("1200", "C", "EUR", "99.00")], status="parked"),
     je("JE-12", "2026-11-06", [("1210", "D", "USD", "40.00"), ("8000", "C", "USD", "40.00")], status="parked")])),
 ("entries of 31 October and 1 December are left out; those of 1 and 30 November are in",
  ["R1", "R8"], tb(*NOV, BASE, [
     je("JE-20", "2026-10-31", [("6000", "D", "EUR", "11.00"), ("1200", "C", "EUR", "11.00")]),
     je("JE-21", "2026-11-01", [("6000", "D", "EUR", "22.00"), ("1200", "C", "EUR", "22.00")]),
     je("JE-22", "2026-11-30", [("6000", "D", "EUR", "33.00"), ("1200", "C", "EUR", "33.00")]),
     je("JE-23", "2026-12-01", [("6000", "D", "EUR", "44.00"), ("1200", "C", "EUR", "44.00")])])),
 ("red storno: a negative debit lowers the account's debits (tempting: add 200.00 to its credits)",
  ["R4", "R5"], tb(*NOV, BASE, [
     je("JE-30", "2026-11-05", [("6000", "D", "EUR", "1500.00"), ("1200", "C", "EUR", "1500.00")]),
     je("JE-31", "2026-11-09", [("6000", "D", "EUR", "-200.00"), ("1200", "C", "EUR", "-200.00")])])),
 ("a red storno line inside an entry: debits 500.00 and -200.00 balance a credit of 300.00 (tempting: compare sizes and reject)",
  ["R3", "R4"], tb(*NOV, BASE, [
     je("JE-35", "2026-11-14", [("6000", "D", "EUR", "500.00"), ("6000", "D", "EUR", "-200.00"), ("1200", "C", "EUR", "300.00")])])),
 ("one account in three currencies gives three rows, in order of currency code, and totals for each currency",
  ["R5", "R6", "R7"], tb(*NOV, [ob("1250", "USD", "100.00"), ob("1250", "EUR", "50.00"), ob("3000", "EUR", "-50.00"), ob("3000", "USD", "-100.00")], [
     je("JE-40", "2026-11-10", [("1250", "D", "GBP", "75.50"), ("8000", "C", "GBP", "75.50")]),
     je("JE-41", "2026-11-11", [("1250", "D", "USD", "20.00"), ("8000", "C", "USD", "20.00")])])),
 ("yen have no decimals: an entry in JPY posts and gets its own rows and totals",
  ["R3", "R5", "R7"], tb(*NOV, [ob("1260", "JPY", "250000"), ob("3000", "JPY", "-250000")], [
     je("JE-50", "2026-11-18", [("6300", "D", "JPY", "18500"), ("1260", "C", "JPY", "18500")])])),
 ("an entry with a USD debit and an EUR credit of the same figure is rejected: it does not balance in one currency",
  ["R3"], tb(*NOV, BASE, [
     je("JE-60", "2026-11-02", [("6000", "D", "EUR", "10.00"), ("1200", "C", "EUR", "10.00")]),
     je("JE-61", "2026-11-03", [("1210", "D", "USD", "100.00"), ("1200", "C", "EUR", "100.00")])])),
 ("two entries a cent out in opposite directions: the currency totals agree, but each entry must balance: reject",
  ["R3"], tb(*NOV, BASE, [
     je("JE-70", "2026-11-02", [("6000", "D", "EUR", "80.01"), ("1200", "C", "EUR", "80.00")]),
     je("JE-71", "2026-11-03", [("6000", "D", "EUR", "19.99"), ("1200", "C", "EUR", "20.00")])])),
 ("a posted entry that is one cent out on the last day of the period rejects the whole trial balance",
  ["R3", "R1"], tb(*NOV, BASE, [
     je("JE-75", "2026-11-04", [("1210", "D", "USD", "10.00"), ("8000", "C", "USD", "10.00")]),
     je("JE-76", "2026-11-30", [("6000", "D", "EUR", "45.00"), ("6010", "D", "EUR", "5.01"), ("1200", "C", "EUR", "50.00")])])),
 ("a zero opening balance without postings is left out; an account that moved and closes at zero stays in (tempting: drop zero closings)",
  ["R6"], tb(*NOV, BASE + [ob("1300", "EUR", "0.00"), ob("1400", "EUR", "0.00")], [
     je("JE-80", "2026-11-07", [("1400", "D", "EUR", "300.00"), ("8000", "C", "EUR", "300.00")]),
     je("JE-81", "2026-11-21", [("1200", "D", "EUR", "300.00"), ("1400", "C", "EUR", "300.00")])])),
 ("an account with an opening balance but no postings is listed with zero debits and credits; a currency with no postings has totals 0.00",
  ["R6", "R7"], tb(*NOV, [ob("1200", "EUR", "700.00"), ob("1230", "CHF", "1200.00"), ob("3000", "CHF", "-1200.00"), ob("3000", "EUR", "-700.00")], [
     je("JE-85", "2026-11-16", [("6000", "D", "EUR", "65.00"), ("1200", "C", "EUR", "65.00")])])),
 ("debit and credit on the same account in one entry are both turnover, not netted",
  ["R4", "R5"], tb(*NOV, BASE, [
     je("JE-90", "2026-11-25", [("1200", "D", "EUR", "400.00"), ("1200", "C", "EUR", "400.00")]),
     je("JE-91", "2026-11-26", [("1200", "D", "EUR", "50.00"), ("6000", "C", "EUR", "50.00")])])),
 ("rows come in order of account number, whatever the order of postings and openings; an overdrawn bank account turns to a credit balance",
  ["R5", "R6"], tb(*NOV, [ob("3000", "EUR", "-1000.00"), ob("1200", "EUR", "1000.00")], [
     je("JE-95", "2026-11-08", [("9000", "D", "EUR", "10.00"), ("0400", "C", "EUR", "10.00")]),
     je("JE-96", "2026-11-09", [("6000", "D", "EUR", "1250.00"), ("1200", "C", "EUR", "1250.00")])])),
 ("a quarter in three currencies with a red storno, parked and out-of-period entries; the count is only the posted entries of the quarter (its parked entry does not balance)",
  ["R1", "R2", "R4", "R5", "R6", "R7", "R8"], tb("2026-07-01", "2026-09-30",
     [ob("1200", "EUR", "25000.00"), ob("1210", "USD", "12000.00"), ob("1260", "JPY", "900000"),
      ob("3000", "EUR", "-25000.00"), ob("3000", "USD", "-12000.00"), ob("3000", "JPY", "-900000")], [
     je("JE-100", "2026-06-30", [("6000", "D", "EUR", "77.00"), ("1200", "C", "EUR", "77.00")]),
     je("JE-101", "2026-07-01", [("6000", "D", "EUR", "1234.56"), ("1576", "D", "EUR", "234.57"), ("1200", "C", "EUR", "1469.13")]),
     je("JE-102", "2026-08-15", [("1210", "D", "USD", "3300.00"), ("8000", "C", "USD", "3300.00")]),
     je("JE-103", "2026-08-16", [("8000", "C", "USD", "-300.00"), ("1210", "D", "USD", "-300.00")]),
     je("JE-104", "2026-09-01", [("6300", "D", "JPY", "48000"), ("1260", "C", "JPY", "48000")]),
     je("JE-105", "2026-09-29", [("6000", "D", "EUR", "10.00")], status="parked"),
     je("JE-106", "2026-09-30", [("1576", "C", "EUR", "234.57"), ("1200", "D", "EUR", "234.57")]),
     je("JE-107", "2026-10-01", [("6300", "D", "JPY", "1000"), ("1260", "C", "JPY", "1000")])])),
]
