"""Input rows of t37 (the first two are the public examples) and how the reference is called.
An entry is [reference, booking date, value date, amount]; a hold is [reference, authorised, amount, settled or ""]."""
from decimal import Decimal


def call(m, inp):
    st = m.account_statement(Decimal(inp["opening"]), inp["start"], inp["end"], Decimal(inp["overdraft"]),
                             [m.Entry(r, b, v, Decimal(a)) for r, b, v, a in inp["entries"]],
                             [m.CardHold(r, d, Decimal(a), s) for r, d, a, s in inp["holds"]])
    return ([f"{l.reference} {l.amount} {l.balance}" for l in st.lines]
            + [str(x) for x in (st.booked_balance, st.value_dated_balance, st.open_holds, st.available)])


def stmt(start, end, opening, overdraft, entries, holds=()):
    return {"start": start, "end": end, "opening": opening, "overdraft": overdraft,
            "entries": [list(e) for e in entries], "holds": [list(h) for h in holds]}


MAR = ("2025-03-01", "2025-03-31")

ROWS = [
 ("public example 1", [], stmt(*MAR, "1000.00", "500.00",
     [("RENT", "2025-03-01", "2025-03-01", "-900.00"), ("SALARY", "2025-03-28", "2025-03-28", "2500.00")],
     [("H1", "2025-03-30", "45.00", "")])),
 ("public example 2", [], stmt("2025-04-01", "2025-04-30", "-200.00", "1000.00",
     [("CARD-881", "2025-04-02", "2025-04-01", "-35.00"), ("TRANSFER", "2025-04-15", "2025-04-15", "300.00")],
     [("H7", "2025-04-10", "60.00", "2025-04-12")])),
 ("entries come out of order: sort by booking date (not value date), and same-day entries keep the order given",
  ["R1", "R2"], stmt(*MAR, "500.00", "0.00",
     [("C", "2025-03-12", "2025-03-12", "-20.00"), ("A", "2025-03-05", "2025-03-07", "100.00"),
      ("B2", "2025-03-09", "2025-03-09", "-50.00"), ("B1", "2025-03-09", "2025-03-04", "-30.00"),
      ("B3", "2025-03-09", "2025-03-08", "15.00")])),
 ("entries booked the day before and the day after the period are left out; the first and last day are in",
  ["R3", "R4"], stmt(*MAR, "300.00", "0.00",
     [("FEB", "2025-02-28", "2025-02-28", "-40.00"), ("FIRST", "2025-03-01", "2025-03-01", "10.00"),
      ("LAST", "2025-03-31", "2025-03-31", "-5.00"), ("APR", "2025-04-01", "2025-04-01", "70.00")])),
 ("a cheque paid in on the last day with value date 2 April: in the booked balance, not in the value-dated balance, not available",
  ["R5", "R7"], stmt(*MAR, "1200.00", "0.00",
     [("ATM", "2025-03-20", "2025-03-20", "-200.00"), ("CHEQUE", "2025-03-31", "2025-04-02", "750.00")])),
 ("a debit booked on the last day with value date 1 April: left out of the value-dated balance, but it already reduces the available balance",
  ["R5", "R7", "R8"], stmt(*MAR, "800.00", "200.00",
     [("TAX", "2025-03-31", "2025-04-01", "-300.00"), ("REFUND", "2025-03-14", "2025-03-14", "25.00")])),
 ("a correction booked in the period with a value date before the period counts like any other entry",
  ["R4", "R5"], stmt(*MAR, "100.00", "0.00",
     [("FEE-REV", "2025-03-03", "2025-02-26", "12.50"), ("TRANSFER", "2025-03-10", "2025-03-10", "-60.00")])),
 ("a hold authorised on 24 March is still open at the end of 31 March, the seventh day after (boundary of the lapse rule)",
  ["R6"], stmt(*MAR, "400.00", "0.00", [], [("H1", "2025-03-24", "80.00", "")])),
 ("a hold authorised on 23 March lapsed at the end of 30 March",
  ["R6"], stmt(*MAR, "400.00", "0.00", [], [("H1", "2025-03-23", "80.00", ""), ("H2", "2025-03-29", "19.99", "")])),
 ("a hold collected on the last day is gone; one collected on 1 April is still open; one authorised on 1 April does not count yet",
  ["R6"], stmt(*MAR, "1000.00", "0.00",
     [("SHOP", "2025-03-31", "2025-03-31", "-64.10")],
     [("H1", "2025-03-28", "64.10", "2025-03-31"), ("H2", "2025-03-30", "120.00", "2025-04-01"), ("H3", "2025-04-01", "33.00", "")])),
 ("leap year: at the end of 1 March 2024, a hold from 23 February is in its seventh day and open; one from 22 February has lapsed",
  ["R6", "R9"], stmt("2024-02-01", "2024-03-01", "250.00", "0.00",
     [("GROCER", "2024-02-26", "2024-02-26", "-48.00")],
     [("H1", "2024-02-23", "30.00", ""), ("H2", "2024-02-22", "45.00", "")])),
 ("overdrawn account: holds and a credit not yet valued take the available balance below zero",
  ["R5", "R7", "R8"], stmt(*MAR, "-150.00", "300.00",
     [("LOAN", "2025-03-15", "2025-03-15", "-400.00"), ("DEPOSIT", "2025-03-31", "2025-04-01", "200.00")],
     [("H1", "2025-03-29", "95.00", "")])),
 ("no entries booked in the period, only one booked after it: the closing figures are the opening balance, with the holds taken off the available balance",
  ["R3", "R6", "R7"], stmt(*MAR, "75.25", "100.00",
     [("LATE", "2025-04-02", "2025-04-02", "500.00")],
     [("H1", "2025-03-27", "20.25", ""), ("H2", "2025-03-25", "5.00", "2025-03-26")])),
 ("year end: December statement with a credit valued in January, an entry booked in January left out, and a hold from 26 December",
  ["R3", "R5", "R6", "R7"], stmt("2025-12-01", "2025-12-31", "3000.00", "1500.00",
     [("XMAS", "2025-12-22", "2025-12-22", "-499.99"), ("BONUS", "2025-12-31", "2026-01-02", "1250.00"),
      ("JAN", "2026-01-02", "2026-01-02", "-100.00"), ("INTEREST", "2025-12-31", "2025-12-31", "0.37")],
     [("H1", "2025-12-26", "210.00", ""), ("H2", "2025-12-23", "15.00", "")])),
 ("a quarter's statement: many entries in mixed order, a credit and a debit both valued after the end",
  ["R1", "R2", "R5", "R7", "R8"], stmt("2025-01-01", "2025-03-31", "5432.10", "2000.00",
     [("FEB-1", "2025-02-03", "2025-02-03", "-1200.00"), ("JAN-1", "2025-01-02", "2025-01-02", "-89.90"),
      ("MAR-2", "2025-03-31", "2025-04-01", "-310.00"), ("JAN-2", "2025-01-31", "2025-01-31", "2900.00"),
      ("MAR-1", "2025-03-31", "2025-04-03", "640.00"), ("FEB-2", "2025-02-28", "2025-02-27", "-15.75"),
      ("DEC", "2024-12-31", "2024-12-31", "-60.00")],
     [("H1", "2025-03-31", "42.00", "")])),
 ("weekly statement: a hold authorised before the period started is still open; one collected before the period is not",
  ["R6", "R7"], stmt("2025-03-03", "2025-03-09", "640.00", "250.00",
     [("TAXI", "2025-03-04", "2025-03-04", "-23.40"), ("HOTEL", "2025-03-07", "2025-03-07", "-389.00")],
     [("H1", "2025-03-02", "55.00", ""), ("H2", "2025-02-28", "389.00", "2025-03-07"), ("H3", "2025-02-27", "18.00", "2025-03-01")])),
]
