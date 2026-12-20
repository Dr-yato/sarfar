"""Input rows of t34 (the first two are the public examples) and how the reference is called.
An order is [order_id, amount, frequency, first_date, last_date]; a credit is [date, amount]."""
from decimal import Decimal


def call(m, inp):
    v = m.forecast_orders(Decimal(inp["opening"]), inp["start"], inp["end"],
                          [m.StandingOrder(i, Decimal(a), f, d1, d2) for i, a, f, d1, d2 in inp["orders"]],
                          [m.Credit(d, Decimal(a)) for d, a in inp["credits"]])
    return ([f"{e.date} {e.order_id} {e.amount} {e.status}" for e in v.executions]
            + [str(v.total_executed), str(v.total_skipped), str(v.closing_balance)])


def plan(start, end, opening, orders, credits=()):
    return {"start": start, "end": end, "opening": opening, "orders": [list(o) for o in orders],
            "credits": [list(c) for c in credits]}


def monthly(order_id, amount, first, last=""):
    return (order_id, amount, "monthly", first, last)


def quarterly(order_id, amount, first, last=""):
    return (order_id, amount, "quarterly", first, last)


ROWS = [
 ("public example 1", [],
  plan("2025-07-01", "2025-09-30", "10000.00",
       [monthly(1, "1850.00", "2023-06-05"), quarterly(2, "420.00", "2024-02-20")])),
 ("public example 2", [],
  plan("2025-10-01", "2025-12-31", "2000.00",
       [monthly(7, "900.00", "2025-02-10"), quarterly(8, "1500.00", "2024-08-27")],
       [("2025-12-03", "1400.00")])),
 ("an order on the 31st: 28 February, then back to 31 March and 30 April (working on from the February date gives 28 March and 28 April)",
  ["R1", "R2"],
  plan("2025-02-01", "2025-04-30", "5000.00", [monthly(3, "500.00", "2025-01-31")])),
 ("leap year: an order on the 30th is due on 29 February 2024, and its March date, a Saturday, runs on Monday 1 April",
  ["R2", "R3", "R10"],
  plan("2024-01-01", "2024-04-30", "5000.00", [monthly(4, "275.50", "2024-01-30")])),
 ("one order due on Sunday 16 March and one due on Saturday 15 March both run on Monday 17 March, in list order; the money covers only the first of the list",
  ["R3", "R8", "R6"],
  plan("2025-03-01", "2025-03-31", "1000.00",
       [monthly(20, "700.00", "2024-05-16"), monthly(10, "600.00", "2024-05-15")])),
 ("the order on the 31st is due on Saturday 31 May and runs on Monday 2 June: it is not in a list for May",
  ["R5", "R3", "R2"],
  plan("2025-05-01", "2025-05-31", "3000.00",
       [monthly(5, "640.00", "2025-01-31"), monthly(6, "150.00", "2024-03-10")])),
 ("the same order in the list for June: it runs twice, on 2 June (due 31 May) and on 30 June",
  ["R5", "R3", "R2"],
  plan("2025-06-01", "2025-06-30", "3000.00",
       [monthly(5, "640.00", "2025-01-31"), monthly(6, "150.00", "2024-03-10")])),
 ("the last date is itself a due date (12 November): the order still runs that day, and not in December",
  ["R4", "R3"],
  plan("2025-10-01", "2025-12-31", "4000.00", [monthly(9, "333.33", "2024-09-12", "2025-11-12")])),
 ("the last date is Saturday 20 December, a due date: the order still runs on Monday 22 December, after the last date",
  ["R4", "R3"],
  plan("2025-10-01", "2025-12-31", "4000.00", [monthly(11, "410.00", "2024-06-20", "2025-12-20")])),
 ("the last date is one day before the November due date: the order runs in October only; another order ended before the period",
  ["R4"],
  plan("2025-10-01", "2025-12-31", "4000.00",
       [monthly(12, "410.00", "2024-06-20", "2025-11-19"), quarterly(13, "95.00", "2023-01-15", "2025-07-15")])),
 ("a quarterly order from 30 November: 28 February, 30 May, then Saturday 30 August and Sunday 30 November both move to the 1st of the next month",
  ["R1", "R2", "R3"],
  plan("2025-01-01", "2025-12-31", "9000.00", [quarterly(14, "1200.00", "2024-11-30")])),
 ("the balance is exactly the amount of the first order: it runs and leaves 0.00; the second order of one cent is skipped",
  ["R6", "R8"],
  plan("2025-09-01", "2025-09-30", "2450.00",
       [monthly(15, "2450.00", "2025-01-16"), monthly(16, "0.01", "2025-01-16")])),
 ("the first order of the day is one cent more than the balance and is skipped; the smaller one after it still runs",
  ["R6", "R8"],
  plan("2025-09-01", "2025-09-30", "1199.99",
       [monthly(17, "1200.00", "2025-01-16"), monthly(18, "800.00", "2025-01-16")])),
 ("money that comes in on the day of the order is there for it: 1,500.00 runs on 15 September with 100.00 on the account and 2,000.00 coming in",
  ["R7", "R9"],
  plan("2025-09-01", "2025-09-30", "100.00", [monthly(19, "1500.00", "2025-04-15")], [("2025-09-15", "2000.00")])),
 ("skipped in October for lack of money; the money comes a week later but the order waits for November and runs once, not twice",
  ["R6", "R7", "R9"],
  plan("2025-10-01", "2025-12-31", "300.00", [monthly(21, "750.00", "2025-03-06")],
       [("2025-10-13", "2500.00")])),
 ("an order that starts inside the period, on a Sunday, has nothing before its first date; an order that starts after the period has nothing at all",
  ["R11", "R3"],
  plan("2025-10-01", "2025-12-31", "2000.00",
       [monthly(22, "180.00", "2025-11-09"), quarterly(23, "999.00", "2026-01-02"), monthly(24, "60.00", "2025-12-31")])),
 ("no order runs in the period (a quarterly order between two due dates): no lines, and the incoming money still counts for the balance",
  ["R1", "R9"],
  plan("2025-07-01", "2025-08-31", "520.00", [quarterly(25, "880.00", "2025-03-28")],
       [("2025-07-10", "80.00"), ("2025-08-29", "400.00")])),
 ("half a year with five orders: month ends, weekends, an order that ends, one that starts, and four skips",
  ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9", "R11"],
  plan("2025-07-01", "2025-12-31", "3100.00",
       [monthly(31, "1250.00", "2022-01-31"), quarterly(32, "2100.00", "2024-08-30"), monthly(33, "389.90", "2024-02-29", "2025-11-29"),
        monthly(34, "75.00", "2025-09-06"), quarterly(35, "640.00", "2023-10-01")],
       [("2025-07-28", "1500.00"), ("2025-09-01", "1800.00"), ("2025-09-30", "900.00"), ("2025-11-03", "400.00"),
        ("2025-12-01", "2650.00"), ("2025-12-30", "500.00")])),
]
