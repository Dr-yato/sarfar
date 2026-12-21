"""Input rows of t49 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it.
A cost centre is (code, headcount, square metres, PCs); a step is (cost centre, key); a posting is (cost centre, date, amount)."""
import json


def call(m, inp):
    try:
        return json.loads(m.allocate_costs(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def run(run_id, start, end, centres, steps, postings):
    return {"run_id": run_id, "period_from": start, "period_to": end,
            "cost_centres": [{"code": c, "headcount": h, "square_metres": m, "pcs": p} for c, h, m, p in centres],
            "senders": [{"cost_centre": c, "key": k} for c, k in steps],
            "postings": [{"cost_centre": c, "posting_date": d, "amount": eur(a)} for c, d, a in postings]}


MAR = ("2026-03-01", "2026-03-31")
STD = [("CANTEEN", 3, "80", 1), ("IT", 4, "50", 6), ("PROD", 20, "600", 4), ("SALES", 8, "120", 10)]

ROWS = [
 ("public example 1", [], run("2026-03", *MAR, STD, [("CANTEEN", "headcount"), ("IT", "pcs")],
     [("CANTEEN", "2026-03-31", "7000.00"), ("IT", "2026-03-15", "12000.00"), ("PROD", "2026-03-20", "50000.00"),
      ("SALES", "2026-03-20", "20000.00")])),
 ("public example 2", [], run("2026-04", "2026-04-01", "2026-04-30",
     [("BUILDINGS", 1, "20", 1), ("WORKSHOP", 6, "150.5", 2), ("OFFICE", 5, "49.5", 5)], [("BUILDINGS", "square_metres")],
     [("BUILDINGS", "2026-04-01", "1500.00"), ("BUILDINGS", "2026-04-30", "900.00")])),
 ("three equal keys: 1,000.00 gives 333.33 three times; the missing cent goes to the first of the tied largest, not the last",
  ["R6", "R7"], run("2026-05", "2026-05-01", "2026-05-31",
     [("BUILDINGS", 0, "40", 0), ("LAB", 3, "100", 2), ("STORE", 2, "100", 1), ("ADMIN", 4, "100", 5)], [("BUILDINGS", "square_metres")],
     [("BUILDINGS", "2026-05-31", "1000.00")])),
 ("the rounding difference goes to the receiver with the largest key, here the second one: 535.71, 1,607.15, 357.14 (largest remainder would differ)",
  ["R6", "R7"], run("2026-06", "2026-06-01", "2026-06-30",
     [("IT", 2, "30", 0), ("PROD", 10, "400", 3), ("SALES", 6, "90", 9), ("ADMIN", 3, "60", 2)], [("IT", "pcs")],
     [("IT", "2026-06-10", "1800.00"), ("IT", "2026-06-25", "700.00")])),
 ("an exact half cent rounds up: 2,345.65 / 2 = 1,172.825 -> 1,172.83 twice, one cent too much taken back from the first (banker's rounding gives 1,172.82 + 1,172.83 the other way round)",
  ["R6", "R7"], run("2026-07", "2026-07-01", "2026-07-31",
     [("CANTEEN", 2, "60", 0), ("PLANT-A", 5, "300", 1), ("PLANT-B", 5, "280", 1)], [("CANTEEN", "headcount")],
     [("CANTEEN", "2026-07-31", "2345.65")])),
 ("postings of the day before and the day after the period are left out; the first and the last day count",
  ["R1"], run("2026-03", *MAR, STD, [("CANTEEN", "headcount"), ("IT", "pcs")],
     [("CANTEEN", "2026-02-28", "500.00"), ("CANTEEN", "2026-03-01", "3200.00"), ("IT", "2026-03-31", "4200.00"),
      ("IT", "2026-04-01", "999.00"), ("PROD", "2026-03-31", "15000.00"), ("SALES", "2026-04-01", "800.00")])),
 ("a receiver with none of the key gets no allocation line but is still in the cost centre list",
  ["R4", "R8", "R9"], run("2026-03", *MAR,
     [("IT", 5, "60", 0), ("WAREHOUSE", 7, "900", 0), ("PROD", 25, "700", 6), ("SALES", 9, "140", 11)], [("IT", "pcs")],
     [("IT", "2026-03-05", "8500.00"), ("WAREHOUSE", "2026-03-05", "3000.00"), ("PROD", "2026-03-05", "41000.00")])),
 ("the steps run in the order of the run, not the cost centre list: IT first, so the canteen receives IT costs and passes them on",
  ["R2", "R3", "R8"], run("2026-03", *MAR, STD, [("IT", "pcs"), ("CANTEEN", "headcount")],
     [("CANTEEN", "2026-03-31", "7000.00"), ("IT", "2026-03-15", "12000.00"), ("PROD", "2026-03-20", "50000.00"),
      ("SALES", "2026-03-20", "20000.00")])),
 ("the canteen's income exceeds its costs: a negative amount is passed on, shares rounded half away from zero and the difference on the largest key",
  ["R1", "R6", "R7"], run("2026-08", "2026-08-01", "2026-08-31",
     [("CANTEEN", 2, "120", 1), ("PROD", 9, "800", 3), ("LOGISTICS", 2, "650", 1), ("ADMIN", 3, "200", 4)], [("CANTEEN", "headcount")],
     [("CANTEEN", "2026-08-31", "6200.00"), ("CANTEEN", "2026-08-31", "-7200.00"), ("PROD", "2026-08-15", "30000.00")])),
 ("a posting for a cost centre that is not in the list rejects the run",
  ["R10"], run("2026-03", *MAR, STD, [("CANTEEN", "headcount"), ("IT", "pcs")],
     [("CANTEEN", "2026-03-31", "7000.00"), ("MARKETING", "2026-03-12", "1500.00")])),
 ("a step for a cost centre that is not in the list rejects the run",
  ["R10"], run("2026-03", *MAR, STD, [("CANTEEN", "headcount"), ("FLEET", "headcount")],
     [("CANTEEN", "2026-03-31", "7000.00")])),
 ("IT comes after the canteen and nobody left has a PC: reject (the canteen has one but is done)",
  ["R3", "R11"], run("2026-03", *MAR,
     [("CANTEEN", 2, "50", 1), ("IT", 3, "40", 4), ("YARD", 6, "2000", 0), ("FORKLIFTS", 4, "300", 0)],
     [("CANTEEN", "headcount"), ("IT", "pcs")], [("CANTEEN", "2026-03-31", "1200.00"), ("IT", "2026-03-31", "3000.00")])),
 ("a service cost centre without own postings passes on what it received; its own key does not count in its own step",
  ["R2", "R3", "R5", "R9"], run("2026-09", "2026-09-01", "2026-09-30",
     [("BUILDINGS", 0, "0", 0), ("IT", 3, "45", 9), ("ASSEMBLY", 14, "820", 3), ("DESIGN", 6, "130", 8)],
     [("BUILDINGS", "square_metres"), ("IT", "pcs")], [("BUILDINGS", "2026-09-30", "4995.00"), ("ASSEMBLY", "2026-09-30", "22000.00")])),
 ("corrections inside the period reduce the cost passed on; shares of 1,234.55 over 3, 3 and 1",
  ["R1", "R6", "R7"], run("2026-10", "2026-10-01", "2026-10-31",
     [("IT", 1, "20", 2), ("SHOP-1", 4, "110", 3), ("SHOP-2", 4, "95", 3), ("HQ", 3, "60", 1)], [("IT", "pcs")],
     [("IT", "2026-10-02", "1500.00"), ("IT", "2026-10-20", "-265.45"), ("SHOP-1", "2026-10-31", "9000.00")])),
 ("three steps: received shares are rounded before the next step, so every step passes on whole cents and the final costs add up to all postings",
  ["R2", "R3", "R6", "R8", "R9"], run("2026-11", "2026-11-01", "2026-11-30",
     [("BUILDINGS", 1, "35", 1), ("CANTEEN", 4, "210", 1), ("IT", 5, "65", 7), ("PROD-1", 31, "1450.5", 6),
      ("PROD-2", 17, "980.25", 4), ("SALES", 11, "260", 13), ("ADMIN", 7, "190", 9)],
     [("BUILDINGS", "square_metres"), ("CANTEEN", "headcount"), ("IT", "pcs")],
     [("BUILDINGS", "2026-11-30", "18733.33"), ("CANTEEN", "2026-11-30", "9411.11"), ("CANTEEN", "2026-11-03", "-1250.00"),
      ("IT", "2026-11-30", "14999.99"), ("PROD-1", "2026-11-30", "88000.00"), ("PROD-2", "2026-11-30", "61000.00"),
      ("SALES", "2026-11-30", "35000.00"), ("ADMIN", "2026-11-30", "17500.00"), ("IT", "2026-12-01", "350.00")])),
 ("a run for February of a leap year: 29 February counts, 1 March does not, and buildings are allocated by fractional square metres",
  ["R1", "R6", "R7"], run("2028-02", "2028-02-01", "2028-02-29",
     [("BUILDINGS", 0, "12.5", 0), ("LAB", 4, "87.25", 3), ("OFFICE", 6, "61.75", 6)], [("BUILDINGS", "square_metres")],
     [("BUILDINGS", "2028-02-29", "3000.01"), ("BUILDINGS", "2028-03-01", "400.00")])),
]
