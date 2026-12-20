"""Input rows of t39 (the first two are the public examples) and how the reference is called."""
from decimal import Decimal


def call(m, inp):
    try:
        p = m.payout(m.Deposit(Decimal(inp["principal"]), Decimal(inp["rate"]), Decimal(inp["break_rate"]), inp["start"],
                               inp["maturity"], inp["conv"], inp["back"]), Decimal(inp["exemption"]))
    except ValueError:
        return "ERROR"
    return [str(x) for x in (p.interest, p.exemption_used, p.tax, p.surcharge, p.paid_out)]


def dep(principal, rate, conv, start, maturity, exemption="0.00", back="", break_rate="0.5"):
    return {"principal": principal, "rate": rate, "break_rate": break_rate, "start": start, "maturity": maturity,
            "conv": conv, "back": back, "exemption": exemption}


ROWS = [
 ("public example 1", [], dep("10000.00", "3.0", "ACT/360", "2025-01-15", "2025-07-15")),
 ("public example 2", [], dep("50000.00", "2.5", "30E/360", "2025-03-01", "2026-03-01", "100.00", "2025-09-01")),
 ("ACT/365F over 29 February 2024: 366 days over 365, interest 732.00 (a 366-day year gives 730.00); the exemption covers it all",
  ["R1", "R2"], dep("20000.00", "3.65", "ACT/365F", "2024-01-01", "2025-01-01", "1000.00")),
 ("30E/360 from 2025-01-31 to 2025-07-31 is 180 days (actual 181); surcharge 2.475 rounds down to 2.47",
  ["R3", "R8"], dep("12000.00", "3", "30E/360", "2025-01-31", "2025-07-31")),
 ("30E/360 from 2025-01-15 to 2025-03-31 is 75 days (30/360 US gives 76); interest 150.00 exactly uses up the 150.00 exemption",
  ["R3", "R6"], dep("36000.00", "2.0", "30E/360", "2025-01-15", "2025-03-31", "150.00")),
 ("tax on 99.99 is 24.99 (rounded down) and surcharge 1.37: 26.36 together; 26.375% in one go gives 26.37",
  ["R7", "R8"], dep("9999.00", "1", "ACT/360", "2025-01-10", "2026-01-05")),
 ("part of the exemption: 801.00 used, 1,592.42 taxed; tax 398.105 and surcharge 21.8955 round down (commercially 398.11 and 21.90)",
  ["R2", "R6", "R7", "R8"], dep("100000.00", "3.2", "ACT/365F", "2025-02-01", "2025-11-01", "801.00")),
 ("paid back 29 days after the start: no interest at all",
  ["R5"], dep("40000.00", "2.8", "ACT/360", "2025-05-01", "2025-11-01", "0.00", "2025-05-30", "0.6")),
 ("paid back exactly 30 days after the start: earns the break rate, 20.00",
  ["R4", "R5"], dep("40000.00", "2.8", "ACT/360", "2025-05-01", "2025-11-01", "0.00", "2025-05-31", "0.6")),
 ("30E/360 deposit paid back on 2025-03-02 after 29 calendar days (31 days in 30E/360): no interest",
  ["R5"], dep("30000.00", "2.4", "30E/360", "2025-02-01", "2025-08-01", "0.00", "2025-03-02")),
 ("ACT/365F deposit broken after 165 days: break rate for the days actually held",
  ["R2", "R4"], dep("25000.00", "4", "ACT/365F", "2025-03-10", "2026-03-10", "10.00", "2025-08-22", "0.25")),
 ("convention 30/360 is not one we support: rejected",
  ["R9"], dep("5000.00", "2", "30/360", "2025-01-01", "2025-07-01")),
 ("interest is exactly 123.445 and rounds to 123.45 (half-even gives 123.44); boundary on commercial rounding",
  ["R1", "R10"], dep("12344.50", "1", "ACT/360", "2025-01-10", "2026-01-05")),
 ("small interest 0.75: tax 0.1875 rounds down to 0.18 and the surcharge on it to 0.00",
  ["R7", "R8"], dep("300.00", "1", "ACT/360", "2025-04-01", "2025-06-30")),
 ("ACT/360 over February 2024: 29 days",
  ["R1"], dep("72000.00", "3.5", "ACT/360", "2024-02-01", "2024-03-01", "50.00")),
 ("30E/360 from 2025-11-30 to 2026-02-28 is 88 days (actual 90); the end of February is not moved to the 30th",
  ["R3", "R6"], dep("45000.00", "2.75", "30E/360", "2025-11-30", "2026-02-28", "120.00")),
 ("a large deposit for six months, ACT/365F, partly exempt",
  ["R2", "R6", "R7", "R8"], dep("1000000.00", "3.35", "ACT/365F", "2025-06-16", "2025-12-16", "1000.00")),
]
