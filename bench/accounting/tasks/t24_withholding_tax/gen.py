"""Rows for t24_withholding_tax: (why, [rule ids], input). The first two are the public examples.
A payment is [supplier, date, fee, vat]; a certificate is [supplier, valid_from, valid_until]."""
from decimal import Decimal


def call(m, inp):
    r = m.withholding([m.Payment(s, d, Decimal(f), Decimal(v)) for s, d, f, v in inp["payments"]],
                      [m.Certificate(s, a, b) for s, a, b in inp["certificates"]])
    return [f"{p.withheld} {p.transferred}" for p in r]


def run(payments, certificates=None):
    return {"payments": payments, "certificates": certificates or []}


ROWS = [
 ("public example 1", [], run([["anna", "2025-02-10", "1500.00", "285.00"], ["anna", "2025-04-15", "1500.00", "285.00"]])),
 ("public example 2", [], run([["ben", "2025-05-05", "3000.00", "0.00"]], [["ben", "2025-01-01", "2025-12-31"]])),
 ("fees reach exactly 2,400.00: nothing withheld; the next 100.00 is all above it",
  ["R1", "R2"], run([["cleo", "2025-01-20", "1200.00", "0.00"], ["cleo", "2025-02-20", "1200.00", "0.00"], ["cleo", "2025-03-20", "100.00", "0.00"]])),
 ("a single payment above the threshold: only the part above 2,400.00, not the whole fee",
  ["R1", "R2", "R3"], run([["dev", "2025-06-01", "5000.00", "950.00"]])),
 ("withholding on the fee only, never on the VAT (15% of fee + VAT would be 42.75 more)",
  ["R3", "R7"], run([["eli", "2025-03-01", "2400.00", "456.00"], ["eli", "2025-04-01", "1500.00", "285.00"]])),
 ("a new calendar year starts from zero: the January payment is free again",
  ["R4", "R2"], run([["fay", "2024-11-15", "2000.00", "0.00"], ["fay", "2024-12-20", "1000.00", "0.00"], ["fay", "2025-01-10", "1000.00", "0.00"]])),
 ("payments under a certificate still count: after it ends the freelancer is already over 2,400.00",
  ["R5", "R6"], run([["gus", "2025-02-01", "2000.00", "380.00"], ["gus", "2025-07-01", "1000.00", "190.00"]], [["gus", "2025-01-01", "2025-06-30"]])),
 ("payment on the last day of the certificate is still exempt",
  ["R5"], run([["hal", "2025-03-31", "3000.00", "0.00"]], [["hal", "2025-01-01", "2025-03-31"]])),
 ("payment the day after the certificate ends: withheld",
  ["R5", "R2"], run([["hal", "2025-04-01", "3000.00", "0.00"]], [["hal", "2025-01-01", "2025-03-31"]])),
 ("certificate starting later in the year: earlier payments are withheld, later ones are not",
  ["R5", "R6"], run([["ida", "2025-01-15", "2600.00", "0.00"], ["ida", "2025-09-01", "800.00", "0.00"], ["ida", "2025-09-02", "100.00", "0.00"]], [["ida", "2025-09-01", "2025-12-31"]])),
 ("another freelancer's certificate does not help; each freelancer has their own 2,400.00",
  ["R5", "R8"], run([["jo", "2025-05-01", "2000.00", "0.00"], ["kai", "2025-05-02", "2000.00", "0.00"], ["jo", "2025-05-03", "1000.00", "0.00"], ["kai", "2025-05-04", "1000.00", "0.00"]], [["kai", "2025-01-01", "2025-12-31"]])),
 ("half cent: 15% of 10.30 = 1.545 -> 1.55 (half-even gives 1.54)",
  ["R9"], run([["lou", "2025-03-03", "2410.30", "0.00"]])),
 ("each payment rounded on its own: three times 15% of 0.10 = 0.015 -> 0.02, 0.06 in all (rounding the year total gives 0.05)",
  ["R9", "R2"], run([["max", "2025-01-05", "2400.00", "0.00"], ["max", "2025-01-06", "0.10", "0.00"], ["max", "2025-01-07", "0.10", "0.00"], ["max", "2025-01-08", "0.10", "0.00"]])),
 ("renewed certificate with a gap: only the payment in the gap is withheld",
  ["R5", "R6"], run([["ned", "2025-03-01", "3000.00", "570.00"], ["ned", "2025-07-15", "500.00", "95.00"], ["ned", "2025-09-01", "500.00", "95.00"]],
                    [["ned", "2025-01-01", "2025-06-30"], ["ned", "2025-08-01", "2026-07-31"]])),
 ("year end with interleaved freelancers and a payment crossing the threshold in the new year",
  ["R2", "R4", "R8"], run([["ola", "2024-12-30", "2500.00", "475.00"], ["pia", "2024-12-31", "800.00", "0.00"], ["ola", "2025-01-02", "1900.00", "361.00"], ["pia", "2025-01-03", "2399.99", "0.00"], ["ola", "2025-01-30", "1234.57", "234.57"], ["pia", "2025-02-01", "0.02", "0.00"]])),
 ("exempt payment that crosses the threshold; the next payment is fully subject",
  ["R5", "R6", "R2"], run([["quin", "2025-01-10", "1500.00", "0.00"], ["quin", "2025-05-31", "1500.00", "0.00"], ["quin", "2025-06-01", "333.33", "63.33"]], [["quin", "2025-05-01", "2025-05-31"]])),
]
