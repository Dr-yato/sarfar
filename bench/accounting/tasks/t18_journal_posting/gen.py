"""Rows for t18_journal_posting: (why, [rule ids], input). The first two are the public examples.
An entry is [currency, rate, lines]; a line is [account, side, amount]."""
from decimal import Decimal


def call(m, inp):
    entries = [m.Entry(cur, Decimal(rate), [m.Line(a, s, Decimal(x)) for a, s, x in lines])
               for cur, rate, lines in inp["entries"]]
    try:
        bs = m.post_batch(entries, inp["rounding_account"])
    except ValueError:
        return "ERROR"
    return [f"{b.account} {b.side} {b.amount}" for b in bs]


def batch(entries, rounding_account=6990):
    return {"entries": entries, "rounding_account": rounding_account}


def thirds(rate, d1=6500, d2=6510, d3=6520, c=1600):
    """1,000.00 USD of cost split over three accounts."""
    return ["USD", rate, [[d1, "D", "333.33"], [d2, "D", "333.33"], [d3, "D", "333.34"], [c, "C", "1000.00"]]]


ROWS = [
 ("public example 1", [], batch([["EUR", "1", [[1400, "D", "1190.00"], [8400, "C", "1000.00"], [3806, "C", "190.00"]]]])),
 ("public example 2", [], batch([["USD", "0.92", [[6300, "D", "250.00"], [1600, "C", "250.00"]]],
                                 ["EUR", "1", [[1600, "D", "100.00"], [1200, "C", "100.00"]]]])),
 ("USD cost split three ways at 0.9234: the debits come to 923.41 and the credit to 923.40, so 0.01 is credited to the rounding account",
  ["R3", "R4", "R5", "R8"], batch([thirds("0.9234")])),
 ("the same entry at 0.92: the debits come to 919.99 and the credit to 920.00, so 0.01 is debited to the rounding account",
  ["R3", "R4", "R5"], batch([thirds("0.92")])),
 ("1,250.50 USD x 0.93 = 1,162.965 rounds to 1,162.97 on both sides (half-even gives 1,162.96)",
  ["R3"], batch([["USD", "0.93", [[6300, "D", "1250.50"], [1600, "C", "1250.50"]]]])),
 ("JPY sale at 0.0061: 126,050 yen = 768.905 rounds to 768.91, so the credits are 0.01 higher (half-even gives no difference)",
  ["R3", "R4", "R5"], batch([["JPY", "0.0061", [[1400, "D", "150000"], [8400, "C", "126050"], [3806, "C", "23950"]]]])),
 ("EUR entry one cent out of balance: the batch is rejected (it is not a rounding difference)",
  ["R1"], batch([["EUR", "1", [[1400, "D", "1190.00"], [8400, "C", "1000.00"], [3806, "C", "189.99"]]]])),
 ("two entries are out of balance by +10.00 and -10.00: the batch totals agree, but each entry must balance, so it is rejected",
  ["R1", "R2"], batch([thirds("0.9234"),
                       ["EUR", "1", [[6300, "D", "500.00"], [1600, "C", "490.00"]]],
                       ["EUR", "1", [[6300, "D", "490.00"], [1600, "C", "500.00"]]]])),
 ("JPY entry of 50,012 against 50,011 yen: both come to 305.07 EUR, but the entry does not balance in yen, so it is rejected",
  ["R1"], batch([["JPY", "0.0061", [[6300, "D", "50012"], [1600, "C", "50011"]]]])),
 ("USD entry of 100.00 against 99.99: 92.00 and 91.99 EUR look like a rounding difference, but the entry does not balance in USD",
  ["R1"], batch([["EUR", "1", [[1200, "D", "250.00"], [1400, "C", "250.00"]]],
                 ["USD", "0.92", [[6300, "D", "100.00"], [1600, "C", "99.99"]]]])),
 ("two entries whose rounding differences cancel (0.01 credit, 0.01 debit): the rounding account is at zero and is not listed",
  ["R4", "R5", "R7"], batch([thirds("0.9234"), thirds("0.92")])),
 ("a clearing account is debited and credited 2,500.00 and is left out; account 1600 nets to a debit balance",
  ["R6", "R7"], batch([["EUR", "1", [[1590, "D", "2500.00"], [1200, "C", "2500.00"]]],
                       ["EUR", "1", [[1600, "D", "2500.00"], [1590, "C", "2500.00"]]],
                       ["EUR", "1", [[6300, "D", "1800.00"], [1600, "C", "1800.00"]]]])),
 ("eight-line entry at 0.925: seven debits come to 925.03 against a credit of 925.00, so 0.03 is credited to the rounding account",
  ["R3", "R4", "R5"], batch([["USD", "0.925", [[4810, "D", "142.86"], [4820, "D", "142.86"], [4830, "D", "142.86"], [4840, "D", "142.86"],
                                               [4850, "D", "142.86"], [4860, "D", "142.85"], [4870, "D", "142.85"], [1740, "C", "1000.00"]]]])),
 ("several lines on the same account are each rounded on their own: account 6000 gets 5,586.79 (its USD total converted gives 5,586.78)",
  ["R3", "R4", "R5"], batch([["USD", "0.9255", [[6000, "D", "1850.50"], [6000, "D", "2210.50"], [6000, "D", "1975.50"], [6010, "D", "412.50"],
                                                [6010, "D", "388.50"], [6020, "D", "150.50"], [6020, "D", "95.50"], [1740, "C", "7083.50"]]]])),
 ("KWD entry (three decimal places) at 3.05: three debits of 101.67 against a credit of 305.00",
  ["R1", "R3", "R4", "R5"], batch([["KWD", "3.05", [[6500, "D", "33.333"], [6510, "D", "33.333"], [6520, "D", "33.334"], [1600, "C", "100.000"]]]])),
 ("accounts 440, 800, 1200 and 10000 with rounding account 2990: sorted as numbers, the rounding account in its place",
  ["R5", "R6", "R8"], batch([thirds("0.92", 10000, 800, 440, 1200)], 2990)),
 ("five entries in EUR, GBP and USD on shared accounts: balances net across entries and two rounding differences add up to 0.02",
  ["R3", "R4", "R5", "R6", "R8"],
  batch([["EUR", "1", [[1400, "D", "5950.00"], [8400, "C", "5000.00"], [3806, "C", "950.00"]]],
         ["GBP", "1.1712", [[1400, "D", "1499.40"], [8400, "C", "1249.50"], [3806, "C", "249.90"]]],
         ["USD", "0.9217", [[1600, "D", "1000.00"], [1200, "C", "980.00"], [5736, "C", "20.00"]]],
         ["EUR", "1", [[1200, "D", "5950.00"], [1400, "C", "5950.00"]]],
         thirds("0.9234")])),
]
