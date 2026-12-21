"""Input rows of t50 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it.
A line is (item, quantity, unit price, weight in kg); a charge is (kind, reference, amount)."""
import json


def call(m, inp):
    try:
        return json.loads(m.landed_costs(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def receipt(number, arrived, picked, free, fee, items, charges):
    return {"receipt_number": number, "arrival_date": arrived, "pickup_date": picked, "free_days": free,
            "storage_fee_per_day": eur(fee),
            "items": [{"item": i, "quantity": q, "unit_price": eur(p), "weight_kg": w} for i, q, p, w in items],
            "charges": [{"kind": k, "reference": r, "amount": eur(a)} for k, r, a in charges]}


ROWS = [
 ("public example 1", [], receipt("GR-26-0412", "2026-04-06", "2026-04-08", 5, "45.00",
     [("LAMP-01", 200, "12.00", "400"), ("SHADE-07", 500, "3.00", "100")],
     [("freight", "FW-88123", "1000.00"), ("insurance", "INS-2604", "39.00"), ("customs_duty", "ATB-551", "195.00")])),
 ("public example 2", [], receipt("GR-26-0533", "2026-05-11", "2026-05-20", 7, "60.00",
     [("CHAIR-3", 30, "40.00", "300"), ("TABLE-9", 10, "90.00", "500")],
     [("freight", "FW-90211", "600.00"), ("handling", "HD-117", "80.00")])),
 ("200.00 over three equal weights: 66.66 each after the cut, the two missing cents go to the first two lines (rounding each share gives 66.67 three times)",
  ["R5", "R6"], receipt("GR-26-0601", "2026-06-01", "2026-06-02", 3, "50.00",
     [("BOWL-S", 100, "1.50", "120"), ("BOWL-M", 100, "2.10", "120"), ("BOWL-L", 100, "2.80", "120")],
     [("freight", "FW-1", "200.00")])),
 ("the missing cents go to the biggest cuts, ties to the line higher up: 142.86, 642.86, 214.28 (rounding each share and fixing the difference gives 642.85 and 214.29)",
  ["R5", "R6"], receipt("GR-26-0602", "2026-06-03", "2026-06-05", 5, "50.00",
     [("PUMP-A", 4, "310.00", "200"), ("PUMP-B", 9, "450.00", "900"), ("HOSE-10", 60, "12.40", "300")],
     [("freight", "FW-2", "1000.00")])),
 ("two freight invoices are added up and spread once; spread one by one the cents land elsewhere",
  ["R2", "R5"], receipt("GR-26-0603", "2026-06-08", "2026-06-09", 5, "50.00",
     [("VASE-1", 40, "8.00", "70"), ("VASE-2", 25, "14.00", "70"), ("VASE-3", 10, "30.00", "70")],
     [("freight", "SEA-771", "700.01"), ("freight", "TRK-118", "250.01")])),
 ("a forwarder's credit note lowers the freight before it is spread",
  ["R2", "R1"], receipt("GR-26-0604", "2026-06-10", "2026-06-12", 5, "50.00",
     [("DESK-1", 12, "120.00", "540"), ("DESK-2", 8, "160.00", "460")],
     [("freight", "FW-3", "1450.00"), ("freight", "FW-3-CN", "-235.50"), ("insurance", "INS-3", "28.80")])),
 ("storage: arrived the 3rd, picked up the 9th, 7 days at the terminal with 7 free days: nothing to pay (counting one day too few or too many changes it)",
  ["R3"], receipt("GR-26-0705", "2026-07-03", "2026-07-09", 7, "85.00",
     [("TILE-W", 300, "4.20", "1800"), ("TILE-G", 200, "5.10", "1200")],
     [("freight", "FW-4", "900.00")])),
 ("storage: 8 days at the terminal with 7 free days: one day charged, spread by weight",
  ["R1", "R3"], receipt("GR-26-0706", "2026-07-03", "2026-07-10", 7, "85.00",
     [("TILE-W", 300, "4.20", "1800"), ("TILE-G", 200, "5.10", "1200")],
     [("freight", "FW-4", "900.00")])),
 ("storage over the end of February in a leap year: 27 Feb to 2 Mar 2028 is 5 days, 3 free, 2 charged",
  ["R3"], receipt("GR-28-0301", "2028-02-27", "2028-03-02", 3, "72.50",
     [("RUG-1", 15, "89.00", "210"), ("RUG-2", 25, "45.00", "190"), ("RUG-3", 5, "260.00", "95.5")],
     [("freight", "FW-5", "780.00"), ("customs_duty", "ATB-6", "214.20")])),
 ("a free sample has no value: no insurance or duty, but freight and handling by weight and quantity",
  ["R1", "R7"], receipt("GR-26-0807", "2026-08-04", "2026-08-05", 5, "50.00",
     [("KETTLE-1", 120, "18.50", "360"), ("KETTLE-SAMPLE", 2, "0.00", "6"), ("TOASTER-2", 80, "24.00", "320")],
     [("freight", "FW-6", "686.00"), ("insurance", "INS-6", "64.80"), ("customs_duty", "ATB-7", "189.36"),
      ("handling", "HD-6", "40.40")])),
 ("unit cost to four places, half rounded up: 1,234.57 / 40 = 30.86425 -> 30.8643 (banker's gives 30.8642)",
  ["R8"], receipt("GR-26-0808", "2026-08-10", "2026-08-11", 5, "50.00",
     [("FAN-40", 40, "26.85", "320")],
     [("freight", "FW-7", "160.57")])),
 ("the unit cost comes from the landed cost in cents: 9.83 / 3 = 3.2767 (from the exact share of handling it would be 3.2757)",
  ["R5", "R8"], receipt("GR-26-0809", "2026-08-12", "2026-08-13", 5, "50.00",
     [("CUP-3", 3, "2.99", "1.5"), ("PLATE-9", 4, "4.10", "3.5")],
     [("handling", "HD-8", "2.00")])),
 ("a charge of a kind the receipt does not know (a bank fee) rejects the receipt",
  ["R4"], receipt("GR-26-0910", "2026-09-01", "2026-09-02", 5, "50.00",
     [("BAG-1", 50, "11.00", "60")],
     [("freight", "FW-9", "120.00"), ("bank_fee", "LC-12", "35.00")])),
 ("duty and insurance follow the value, handling the quantity: a light expensive line takes most of the duty and little freight",
  ["R1", "R5"], receipt("GR-26-0911", "2026-09-07", "2026-09-08", 5, "50.00",
     [("WATCH-5", 20, "149.00", "4"), ("CLOCK-2", 60, "21.00", "96"), ("STRAP-1", 300, "1.10", "15")],
     [("freight", "FW-10", "230.00"), ("insurance", "INS-10", "33.33"), ("customs_duty", "ATB-10", "401.11"),
      ("handling", "HD-10", "76.00")])),
 ("picked up on the day of arrival is one day at the terminal; with no free days it is charged",
  ["R3"], receipt("GR-26-1012", "2026-10-12", "2026-10-12", 0, "95.00",
     [("BIKE-1", 6, "380.00", "96"), ("HELMET-2", 40, "22.00", "30")],
     [("freight", "FW-11", "410.00")])),
 ("a full container: six lines, two freight invoices and a credit, storage, insurance, duty and handling, every cent on a line",
  ["R1", "R2", "R3", "R5", "R6", "R8", "R9"], receipt("GR-26-1120", "2026-11-02", "2026-11-13", 7, "67.33",
     [("SOFA-2", 14, "389.00", "980"), ("SOFA-3", 9, "529.00", "855"), ("ARMCH-1", 22, "179.00", "770.5"),
      ("TABLE-C", 18, "99.90", "414"), ("CUSHION", 250, "6.45", "137.5"), ("LAMP-F", 31, "54.20", "201.25")],
     [("freight", "SEA-9001", "3480.00"), ("freight", "TRK-2211", "612.35"), ("freight", "SEA-9001-CN", "-120.00"),
      ("insurance", "INS-1120", "91.17"), ("customs_duty", "ATB-1120", "1083.49"), ("handling", "HD-1120", "171.20")])),
]
