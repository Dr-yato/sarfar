"""The documents of t51 (see make_rules_cases.py). The expected results come from ref.py.

Worked out by hand, from the ticket alone, before the reference was run:

* PUBLIC 1: S-1 4 x 120 = 480 goods, the prepayment of 500 covers them, freight 45 to pay. S-2 6 x 120 = 720, the
  last 20 of the prepayment, 700 to pay. Balance 45 + 700 = 745.
* BUSINESS 1 (thirds of a cent): 9.99 less 15% is 8.4915 each. 3 are 25.4745 -> 25.47; 5 are 42.4575 -> 42.46, so
  the second bills 16.99; 7 are 59.4405 -> 59.44, so the third bills 16.98. Each by itself: 25.47, 16.98, 16.98.
* BUSINESS 2 (held quantities do not count): S-1 is 25.47 + 5000.00 and held. S-2 is 2 x 8.4915 = 16.983 -> 16.98;
  S-3 brings 4 invoiced, 33.966 -> 33.97, so 16.99. Counting the held 3: 16.99 and 16.98. Balance 33.97.
* BUSINESS 3 (freight after a held shipment): 1000 + 30 > 500, held. S-2 is 200 + 30 = 230 to pay, S-3 100. 330.
* BUSINESS 4 (prepayment after a held shipment): S-1 900 - 300 = 600 > 500, held, uses nothing. S-2 400 - 300 = 100.
* BUSINESS 5 (at the limit): 750 + 250 = 1000 is issued; the next cent is held.
* BUSINESS 6 (over the limit, nothing to pay): owed 1500, limit 1000. S-1 200 of 250 prepaid, to pay 0, issued. S-2
  200 with 50 left, 150 to pay, held. S-3 40, prepaid, issued. Left 10, balance 1500.
* BUSINESS 7 (freight is not prepaid): owed 1500, limit 1000, freight 12: every shipment has 12 to pay, all held.
"""
import copy, json
from datetime import date, timedelta


def eur(s):
    return {"amount": s, "currency": "EUR"}


def line(n, article, qty, price, pct="0"):
    return {"line": n, "article": article, "quantity": qty, "unit_price": eur(price), "discount_pct": pct}


def ship(number, day, *lines):
    return {"shipment_number": number, "shipped_on": day, "lines": [{"line": n, "quantity": q} for n, q in lines]}


def req(lines, shipments, freight="0.00", prepaid="0.00", limit="100000.00", owed="0.00", number="AB-7001"):
    return {"order": {"order_number": number, "freight": eur(freight), "prepayment": eur(prepaid), "lines": lines},
            "credit_limit": eur(limit), "open_balance": eur(owed), "shipments": shipments}


PUMP = [line(1, "Pump P40", 10, "120.00")]
SEAL = line(1, "Seal kit", 7, "9.99", "15")

PUBLIC = [
 ("two shipments, freight on the first, the prepayment runs out in the second",
  req(PUMP, [ship("S-1", "2026-03-02", (1, 4)), ship("S-2", "2026-03-16", (1, 6))], "45.00", "500.00", "2000.00")),
 ("the second shipment would pass the credit limit and is held",
  req([line(1, "Desk", 5, "300.00", "10")], [ship("S-7", "2026-04-07", (1, 2)), ship("S-8", "2026-04-14", (1, 3))],
      limit="1000.00", owed="400.00", number="AB-7002")),
 ("more shipped than ordered: refused",
  req([line(1, "Lamp", 4, "35.00")], [ship("S-9", "2026-04-20", (1, 5))], number="AB-7003")),
]


def many(n_lines, n_ship, **kw):
    """A long order: line i is shipped in parts, a few lines in each shipment, dates not in order."""
    lines = [line(10 * i, f"Part {i:02}", 40 + 3 * i, f"{3 + i}.{(37 * i) % 100:02}", ["0", "2.5", "7", "12.5", "33"][i % 5])
             for i in range(1, n_lines + 1)]
    left = {l["line"]: l["quantity"] for l in lines}
    shipments = []
    for s in range(n_ship):
        some = []
        for k in range(3):
            n = 10 * ((s * 2 + k * 3) % n_lines + 1)
            q = min(left[n], 3 + (s * 5 + k) % 7)
            if q and n not in [x for x, _ in some]:
                some.append((n, q))
                left[n] -= q
        day = date(2026, 5, 4) + timedelta(days=(s * 11) % 25)
        shipments.append(ship(f"L-{s + 1:03}", day.isoformat(), *some))
    return req(lines, shipments, **kw)


BUSINESS = [
 ("a line in three deliveries: rounding differences are made good at each invoice (tempting: each delivery rounded by itself, 59.43 in all)",
  ["R1"], req([SEAL], [ship("S-1", "2026-03-02", (1, 3)), ship("S-2", "2026-03-09", (1, 2)), ship("S-3", "2026-03-16", (1, 2))])),
 ("the quantities of a held shipment do not count as invoiced (tempting: go on from everything shipped)",
  ["R1", "R6"], req([SEAL, line(2, "Compressor", 1, "5000.00")],
      [ship("S-1", "2026-03-02", (1, 3), (2, 1)), ship("S-2", "2026-03-09", (1, 2)), ship("S-3", "2026-03-16", (1, 2))], limit="1000.00")),
 ("the first shipment is held: the freight goes on the first invoice issued (tempting: it stays with the first shipment)",
  ["R2", "R6"], req([line(1, "Rack", 13, "100.00")], [ship("S-1", "2026-03-02", (1, 10)), ship("S-2", "2026-03-04", (1, 2)), ship("S-3", "2026-03-06", (1, 1))],
      "30.00", limit="500.00")),
 ("a held shipment uses no prepayment (tempting: the prepayment is used up)",
  ["R3", "R6"], req([line(1, "Rack", 13, "100.00")], [ship("S-1", "2026-03-02", (1, 9)), ship("S-2", "2026-03-04", (1, 4))], prepaid="300.00", limit="500.00")),
 ("exactly at the limit is issued, a cent more is held (tempting: held at the limit)",
  ["R5"], req([line(1, "Rack", 1, "250.00"), line(2, "Clip", 1, "0.01")], [ship("S-1", "2026-03-02", (1, 1)), ship("S-2", "2026-03-03", (2, 1))],
      limit="1000.00", owed="750.00")),
 ("over the limit already: invoices the prepayment covers are issued all the same (tempting: held)",
  ["R3", "R5"], req([line(1, "Rack", 11, "40.00")], [ship("S-1", "2026-03-02", (1, 5)), ship("S-2", "2026-03-03", (1, 5)), ship("S-3", "2026-03-04", (1, 1))],
      prepaid="250.00", limit="1000.00", owed="1500.00")),
 ("over the limit already, and the freight is left to pay because the prepayment is for goods: all held (tempting: freight prepaid)",
  ["R3", "R5"], req([line(1, "Rack", 11, "40.00")], [ship("S-1", "2026-03-02", (1, 5)), ship("S-2", "2026-03-03", (1, 5))],
      "12.00", "450.00", "1000.00", "1500.00")),
 ("shipments listed out of date order, two on one day in the order of the request (tempting: the order of the list, or of the numbers)",
  ["R4"], req([line(1, "Box", 60, "10.00")], [ship("S-1", "2026-03-20", (1, 10)), ship("S-3", "2026-03-06", (1, 20)), ship("S-2", "2026-03-06", (1, 15)), ship("S-4", "2026-03-01", (1, 5))],
      "18.00", "100.00", "420.00")),
 ("a large shipment is held and later smaller ones still go out (tempting: stop at the first held one)",
  ["R6"], req([line(1, "Box", 60, "10.00")], [ship("S-1", "2026-03-01", (1, 10)), ship("S-2", "2026-03-02", (1, 40)), ship("S-3", "2026-03-03", (1, 8)), ship("S-4", "2026-03-04", (1, 2))],
      limit="200.00")),
 ("half a cent is rounded up on the whole quantity: 8.25 less 50% is 4.125 -> 4.13 (tempting: round the unit price first)",
  ["R1"], req([line(1, "Valve", 3, "8.25", "50"), line(2, "Ring", 40, "0.37", "12.5")], [ship("S-1", "2026-03-02", (1, 1), (2, 10)), ship("S-2", "2026-03-03", (1, 2), (2, 30))])),
 ("the prepayment is larger than all goods: the rest is left",
  ["R3"], req(PUMP, [ship("S-1", "2026-03-02", (1, 4)), ship("S-2", "2026-03-16", (1, 1))], "45.00", "5000.00")),
 ("no shipment yet: nothing is invoiced, the prepayment is untouched",
  ["R3"], req(PUMP, [], "45.00", "500.00", "2000.00", "17.20")),
 ("goods given free: the invoice is for the freight alone",
  ["R2"], req([line(1, "Sample", 2, "80.00", "100")], [ship("S-1", "2026-03-02", (1, 2))], "9.90")),
 ("8 lines in 20 shipments, ample limit: every line's rounding carried on",
  ["R1", "R2", "R3", "R4"], many(8, 20, freight="64.50", prepaid="1000.00")),
 ("8 lines in 24 shipments with a tight limit: some are held in between",
  ["R1", "R2", "R3", "R4", "R5", "R6"], many(8, 24, freight="150.00", prepaid="300.00", limit="1400.00", owed="820.00", number="AB-7100")),
 ("5 lines in 15 shipments, first ones held for the freight",
  ["R1", "R2", "R4", "R5", "R6"], many(5, 15, freight="95.00", limit="700.00", owed="480.00", number="AB-7101")),
]


def changed(document, *path_and_value):
    *path, value = path_and_value
    d = copy.deepcopy(document)
    at = d
    for k in path[:-1]:
        at = at[k]
    if value is None:
        del at[path[-1]]
    else:
        at[path[-1]] = value
    return d


GOOD = PUBLIC[0][1]
BAD = [
 ("amount as number", "a unit price written as a number", changed(GOOD, "order", "lines", 0, "unit_price", "amount", 120.5)),
 ("third decimal", "a prepayment finer than a cent", changed(GOOD, "order", "prepayment", "amount", "500.005")),
 ("unknown field", "a discount on a shipped line, which the document does not have", changed(GOOD, "shipments", 1, "lines", 0, "discount_pct", "5")),
 ("key twice", "the credit limit written twice", json.dumps(GOOD, indent=1).replace('"open_balance"', '"credit_limit": {"amount": "9000.00", "currency": "EUR"},\n "open_balance"')),
 ("other currency", "a freight in CHF", changed(GOOD, "order", "freight", "currency", "CHF")),
 ("missing field", "no open balance", changed(GOOD, "open_balance", None)),
 ("broken rule", "too much is shipped only when the held shipment is counted (tempting: count what is invoiced)",
  req([line(1, "Desk", 5, "300.00")], [ship("S-1", "2026-03-02", (1, 4)), ship("S-2", "2026-03-03", (1, 2))], limit="700.00")),
 ("broken rule", "the same order line twice in one shipment", changed(GOOD, "shipments", 0, "lines", [{"line": 1, "quantity": 2}, {"line": 1, "quantity": 2}])),
 ("broken rule", "a shipped line that is not on the order", changed(GOOD, "shipments", 0, "lines", 0, "line", 2)),
 ("broken rule", "a shipment number that is there twice", changed(GOOD, "shipments", 1, "shipment_number", "S-1")),
 ("impossible date", "shipped on 30 February", changed(GOOD, "shipments", 0, "shipped_on", "2026-02-30")),
 ("text as number", "a quantity written as a text", changed(GOOD, "shipments", 0, "lines", 0, "quantity", "4")),
]
