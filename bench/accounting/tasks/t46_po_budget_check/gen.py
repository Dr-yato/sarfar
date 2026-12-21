"""Input rows of t46 (the first two are the public examples) and how the reference is called.
Each input is the document itself, exactly as the solution receives it."""
import json


def call(m, inp):
    try:
        return json.loads(m.check_po_budget(json.dumps(inp)))
    except ValueError:
        return "ERROR"


def eur(s):
    return {"amount": s, "currency": "EUR"}


def ln(no, cc, grp, delivery, qty, price, disc="0"):
    return {"line": no, "cost_center": cc, "account_group": grp, "delivery_date": delivery, "quantity": qty,
            "unit_price": eur(price), "discount_pct": disc}


def bd(cc, grp, year, budget, spent, committed):
    return {"cost_center": cc, "account_group": grp, "year": year, "budget": eur(budget), "spent": eur(spent),
            "committed": eur(committed)}


def po(number, ordered, tol, lines, budgets):
    return {"po_number": number, "order_date": ordered, "tolerance_pct": tol, "lines": lines, "budgets": budgets}


ROWS = [
 ("public example 1", [], po("4500001234", "2026-03-10", "5", [
     ln(10, "4100", "IT-HW", "2026-04-15", 4, "850.00"), ln(20, "4100", "OFFICE", "2026-03-20", 10, "12.50", "10")],
     [bd("4100", "IT-HW", 2026, "20000.00", "12000.00", "3000.00"), bd("4100", "OFFICE", 2026, "2000.00", "1800.00", "50.00")])),
 ("public example 2", [], po("4500001300", "2026-05-04", "5", [ln(10, "5200", "SERVICES", "2026-06-30", 1, "650.00")],
     [bd("5200", "SERVICES", 2026, "10000.00", "9000.00", "600.00")])),
 ("two lines on one budget: each fits alone (1,500 and 1,000 of 2,000), together the second is 500.00 over, beyond the 400.00 tolerance",
  ["R4", "R5", "R7"], po("4500002001", "2026-02-02", "5", [
     ln(10, "3000", "IT-SW", "2026-03-01", 1, "1500.00"), ln(20, "3000", "IT-SW", "2026-03-15", 1, "1000.00")],
     [bd("3000", "IT-SW", 2026, "8000.00", "5000.00", "1000.00")])),
 ("ordered in December 2026, delivered in January 2027: checked against the 2027 budget (2026 is used up)",
  ["R2", "R4"], po("4500002002", "2026-12-10", "5", [ln(10, "6100", "MAINT", "2027-01-15", 2, "1200.00")],
     [bd("6100", "MAINT", 2026, "5000.00", "5000.00", "0.00"), bd("6100", "MAINT", 2027, "6000.00", "0.00", "1200.00")])),
 ("a line exactly at what is available is ok; with 0% tolerance a line one cent above it is over",
  ["R4", "R6", "R8"], po("4500002003", "2026-06-01", "0", [
     ln(10, "4100", "TRAVEL", "2026-06-20", 1, "740.25"), ln(20, "4200", "TRAVEL", "2026-06-20", 1, "300.01")],
     [bd("4100", "TRAVEL", 2026, "3000.00", "1759.75", "500.00"), bd("4200", "TRAVEL", 2026, "3000.00", "2700.00", "0.00")])),
 ("over the budget by exactly the tolerance (500.00 of 5% x 10,000.00) is still tolerance: order needs approval",
  ["R6", "R8"], po("4500002004", "2026-07-07", "5", [ln(10, "5200", "SERVICES", "2026-08-31", 1, "800.00")],
     [bd("5200", "SERVICES", 2026, "10000.00", "9200.00", "500.00")])),
 ("over the budget by one cent more than the tolerance is over: order blocked",
  ["R6", "R7", "R8"], po("4500002005", "2026-07-07", "5", [ln(10, "5200", "SERVICES", "2026-08-31", 1, "800.01")],
     [bd("5200", "SERVICES", 2026, "10000.00", "9200.00", "500.00")])),
 ("tolerance 2.5% of 10,001.00 = 250.025 rounds to 250.03, so a line 250.03 over the budget is still tolerance (half-even gives over)",
  ["R6", "R9"], po("4500002006", "2026-04-01", "2.5", [ln(10, "7000", "LAB", "2026-04-30", 1, "250.03")],
     [bd("7000", "LAB", 2026, "10001.00", "9001.00", "1000.00")])),
 ("no budget for the delivery year, and none for that account group: both lines no budget with null available; order blocked",
  ["R2", "R7", "R10"], po("4500002007", "2026-11-20", "5", [
     ln(10, "4100", "IT-HW", "2027-02-01", 1, "999.00"), ln(20, "4100", "FURNITURE", "2026-12-01", 2, "150.00"),
     ln(30, "4100", "IT-HW", "2026-12-15", 1, "100.00")],
     [bd("4100", "IT-HW", 2026, "20000.00", "15000.00", "0.00")])),
 ("a line that is over still uses up the budget: the next small line on the same budget sees -1,000.00 available and is over too",
  ["R5", "R7"], po("4500002008", "2026-09-09", "5", [
     ln(10, "8800", "EVENTS", "2026-10-01", 1, "5000.00"), ln(20, "8800", "EVENTS", "2026-10-02", 1, "100.00")],
     [bd("8800", "EVENTS", 2026, "4000.00", "0.00", "0.00")])),
 ("line amount rounded per line: 3 x 33.35 less 50% = 50.025 -> 50.03, one cent above the 50.02 available with 0% tolerance (half-even gives 50.02, ok)",
  ["R1", "R8", "R9"], po("4500002009", "2026-01-12", "0", [
     ln(10, "2100", "TOOLS", "2026-01-30", 3, "33.35", "50"), ln(20, "2200", "TOOLS", "2026-01-30", 7, "14.99", "12.5")],
     [bd("2100", "TOOLS", 2026, "1000.00", "900.00", "49.98"), bd("2200", "TOOLS", 2026, "500.00", "0.00", "0.00")])),
 ("what other orders have committed counts: only 200.00 is available, so 300.00 is 100.00 over, beyond the 90.00 tolerance",
  ["R3", "R6"], po("4500002010", "2026-03-03", "3", [ln(10, "3300", "MARKETING", "2026-03-31", 3, "100.00")],
     [bd("3300", "MARKETING", 2026, "3000.00", "1000.00", "1800.00")])),
 ("a budget already overspent beyond its tolerance: available is negative and even a small line is over",
  ["R3", "R6"], po("4500002011", "2026-05-05", "10", [ln(10, "9100", "CATERING", "2026-05-06", 1, "0.50")],
     [bd("9100", "CATERING", 2026, "1000.00", "1200.00", "0.00")])),
 ("a budget is one cost centre AND one account group: three lines on three budgets each fit, though they would not if pooled",
  ["R2", "R4"], po("4500002012", "2026-08-08", "0", [
     ln(10, "4100", "IT-HW", "2026-09-01", 1, "900.00"), ln(20, "4200", "IT-HW", "2026-09-01", 1, "900.00"),
     ln(30, "4100", "OFFICE", "2026-09-01", 1, "900.00")],
     [bd("4100", "IT-HW", 2026, "1000.00", "0.00", "0.00"), bd("4200", "IT-HW", 2026, "1000.00", "0.00", "0.00"),
      bd("4100", "OFFICE", 2026, "1000.00", "0.00", "0.00")])),
 ("lines in two delivery years on one cost centre and group: only lines of the same year use each other's budget",
  ["R2", "R5"], po("4500002013", "2026-11-02", "5", [
     ln(10, "6100", "MAINT", "2026-12-10", 1, "700.00"), ln(20, "6100", "MAINT", "2027-01-10", 1, "700.00"),
     ln(30, "6100", "MAINT", "2026-12-20", 1, "350.00")],
     [bd("6100", "MAINT", 2026, "2000.00", "800.00", "0.00"), bd("6100", "MAINT", 2027, "2000.00", "0.00", "0.00")])),
 ("three lines walk one budget from ok to tolerance (7.5% = 150.00) to over",
  ["R5", "R6", "R7"], po("4500002014", "2026-10-10", "7.5", [
     ln(10, "5500", "FLEET", "2026-10-31", 2, "400.00"), ln(20, "5500", "FLEET", "2026-11-15", 1, "300.00"),
     ln(30, "5500", "FLEET", "2026-11-30", 1, "60.00")],
     [bd("5500", "FLEET", 2026, "2000.00", "750.00", "250.00")])),
 ("a larger order: ok, tolerance and ok lines on several budgets and a discount; no line over, so approval",
  ["R1", "R4", "R5", "R6", "R7"], po("4500002015", "2026-06-15", "4", [
     ln(10, "4100", "IT-HW", "2026-07-01", 12, "189.90", "3"), ln(20, "4100", "OFFICE", "2026-06-30", 40, "4.79"),
     ln(30, "4100", "IT-HW", "2026-07-15", 2, "1249.00", "8"), ln(40, "4300", "IT-HW", "2026-07-01", 5, "310.00"),
     ln(50, "4100", "OFFICE", "2026-07-02", 1, "24.95", "15")],
     [bd("4100", "IT-HW", 2026, "12000.00", "6400.00", "1500.00"), bd("4100", "OFFICE", 2026, "3000.00", "2650.25", "120.00"),
      bd("4300", "IT-HW", 2026, "8000.00", "2000.00", "500.00")])),
]
