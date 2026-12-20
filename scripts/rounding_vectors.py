#!/usr/bin/env python3
"""Write the expected results of SARFAR's rounding money arithmetic (v0.70)
from Python's `decimal` module.

Usage:
    python3 scripts/rounding_vectors.py > crates/sarfarc/tests/data/rounding-vectors.txt

Each line is a SARFAR expression, a tab, and what `echo` must print for it.
`crates/sarfarc/tests/rounding.rs` runs every expression and compares. The
expected values come from `decimal` alone, with 100 digits of precision, so
they do not depend on SARFAR's own arithmetic: `mul`, `div`, `prorate`,
`convert`, `convert_div`, `money(d, code, r)`, and `round_to(x, places, r)`, for every
`Rounding`, positive and negative amounts, exact ties, and currencies with 0,
2, and 3 minor units. Standard library only; the output is the same on every
run.
"""

import decimal
from decimal import Decimal as D

decimal.getcontext().prec = 100

ROUNDINGS = [
    ("HalfUp", decimal.ROUND_HALF_UP),
    ("HalfEven", decimal.ROUND_HALF_EVEN),
    ("HalfDown", decimal.ROUND_HALF_DOWN),
    ("Up", decimal.ROUND_UP),
    ("Down", decimal.ROUND_DOWN),
    ("Floor", decimal.ROUND_FLOOR),
    ("Ceiling", decimal.ROUND_CEILING),
]
PLACES = {"JPY": 0, "EUR": 2, "USD": 2, "KWD": 3}


def quantized(value, places, mode):
    q = value.quantize(D(1).scaleb(-places), rounding=mode)
    # SARFAR has no negative zero.
    return abs(q) if q == 0 else q


def dec_lit(text):
    """`-0.05` as SARFAR writes it: `-0.05d`."""
    return f"{text}d"


def money_lit(text, code):
    return f'money({dec_lit(text)}, "{code}")'


def money_text(value, code):
    return f"{code} {value:f}"


def emit(expr, expected):
    print(f"{expr}\t{expected}")


AMOUNTS = {
    "EUR": ["0.05", "0.15", "0.25", "-0.05", "-0.15", "0.01", "-0.01", "10.00", "19.99", "-19.99", "1234567.89"],
    "JPY": ["5", "15", "-5", "1", "-1", "99", "100"],
    "KWD": ["0.005", "0.015", "-0.005", "1.234", "-12.345"],
}
FACTORS = ["0.5", "-0.5", "1.5", "0.1", "0.19", "0.07", "0.085", "2.675", "0.333333333333333333", "3"]
INT_FACTORS = ["3", "-2", "0"]
DIVISORS = ["0.5", "0.3", "1.1", "-0.07", "0.92", "8", "1.19", "0.000001"]
INT_DIVISORS = ["2", "3", "7", "-3", "1000"]
INT_PARTS = [("1", "3"), ("2", "3"), ("15", "31"), ("-1", "3"), ("1", "-3"), ("30", "360"), ("0", "5"), ("1", "2")]
DEC_PARTS = [("0.5", "1.5"), ("12.5", "100"), ("1", "3"), ("-0.25", "0.5"), ("19", "100")]
MONEY_PARTS = [("1.00", "3.00", "EUR"), ("0.50", "1.50", "USD"), ("1", "8", "JPY"), ("-2.500", "5.000", "KWD")]


def main():
    for name, mode in ROUNDINGS:
        r = f"Rounding.{name}"
        for code, amounts in AMOUNTS.items():
            places = PLACES[code]
            for a in amounts:
                m = money_lit(a, code)
                for f in FACTORS:
                    emit(f"mul({m}, {dec_lit(f)}, {r})", money_text(quantized(D(a) * D(f), places, mode), code))
                for f in INT_FACTORS:
                    emit(f"mul({m}, {f}, {r})", money_text(quantized(D(a) * D(f), places, mode), code))
                for d in DIVISORS:
                    emit(f"div({m}, {dec_lit(d)}, {r})", money_text(quantized(D(a) / D(d), places, mode), code))
                for d in INT_DIVISORS:
                    emit(f"div({m}, {d}, {r})", money_text(quantized(D(a) / D(d), places, mode), code))
                for part, whole in INT_PARTS:
                    emit(
                        f"prorate({m}, {part}, {whole}, {r})",
                        money_text(quantized(D(a) * D(part) / D(whole), places, mode), code),
                    )
                for part, whole in DEC_PARTS:
                    emit(
                        f"prorate({m}, {dec_lit(part)}, {dec_lit(whole)}, {r})",
                        money_text(quantized(D(a) * D(part) / D(whole), places, mode), code),
                    )
                for part, whole, other in MONEY_PARTS:
                    emit(
                        f"prorate({m}, {money_lit(part, other)}, {money_lit(whole, other)}, {r})",
                        money_text(quantized(D(a) * D(part) / D(whole), places, mode), code),
                    )
        # `convert`: the amount times the rate, in the target's minor unit.
        conversions = [
            ("USD", ["100", "-100", "0.01", "19.99", "-19.99"], "JPY", ["151.235", "150.5", "50", "0.5"]),
            ("JPY", ["500", "100", "-100", "1", "3"], "USD", ["0.0065", "0.00125", "0.005", "0.015"]),
            ("EUR", ["1.00", "-1.00", "0.05", "12.34", "1000000.00"], "KWD", ["0.3345", "0.33", "0.0005", "0.01"]),
            ("KWD", ["1.000", "0.005", "-0.005", "12.345"], "EUR", ["2.99", "1", "3.001", "0.5"]),
            ("EUR", ["15.74", "0.25", "-0.25", "0.01"], "USD", ["1.0842", "0.5", "0.1", "1.5"]),
            ("USD", ["5", "0.05", "-0.05"], "KWD", ["2", "0.3055"]),
        ]
        for code, amounts, to, rates in conversions:
            for a in amounts:
                for rate in rates:
                    emit(
                        f'convert({money_lit(a, code)}, "{to}", {dec_lit(rate)}, {r})',
                        money_text(quantized(D(a) * D(rate), PLACES[to], mode), to),
                    )
        # `convert_div`: the amount divided by the rate, in the target's
        # minor unit. The rate is how many units of the amount's currency
        # one unit of the target costs.
        divisions = [
            ("USD", ["100", "-100", "0.01", "19.99", "-19.99", "1"], "EUR", ["1.0850", "8", "0.5", "8.000000000000000001", "7.999999999999999999"]),
            ("JPY", ["500", "100", "-100", "1", "15001"], "EUR", ["163.25", "160", "8", "0.5"]),
            ("EUR", ["1.00", "-1.00", "0.05", "12.34", "1000000.00"], "JPY", ["0.0065", "0.008", "0.04", "0.016"]),
            ("USD", ["1", "0.01", "-0.01", "12.34", "1.25"], "KWD", ["3.25", "8", "16", "3"]),
            ("KWD", ["1.000", "0.005", "-0.005", "12.345"], "USD", ["0.3077", "0.4", "0.016", "3"]),
            ("EUR", ["0.25", "-0.25", "10.00", "0.01"], "EUR", ["8", "3", "0.3", "1"]),
        ]
        for code, amounts, to, rates in divisions:
            for a in amounts:
                for rate in rates:
                    emit(
                        f'convert_div({money_lit(a, code)}, "{to}", {dec_lit(rate)}, {r})',
                        money_text(quantized(D(a) / D(rate), PLACES[to], mode), to),
                    )
        # `money(d, code, r)`: a decimal rounded into a currency.
        raw = {
            "EUR": ["2.345", "2.355", "-2.345", "-2.355", "2.3449", "2.3451", "-2.3451", "0.005", "-0.005", "0.001", "-0.001", "2", "2.5", "2.50", "7.125000000000000001", "-7.124999999999999999"],
            "JPY": ["0.5", "1.5", "2.5", "-0.5", "-1.5", "0.4", "0.6", "-0.6", "100", "0.000000000000000001"],
            "KWD": ["1.0005", "1.0015", "-1.0005", "1.00049", "1.00051", "1.5", "0.0001", "-0.0009"],
        }
        for code, values in raw.items():
            for v in values:
                emit(
                    f'money({dec_lit(v)}, "{code}", {r})',
                    money_text(quantized(D(v), PLACES[code], mode), code),
                )
        # `round_to(d, places, r)` on decimals.
        for v in ["2.345", "2.355", "-2.345", "-2.355", "2.5", "3.5", "-2.5", "0.5", "-0.5", "1.2345678", "-1.2345678", "0.05", "0", "1234.5"]:
            for places in [0, 1, 2, 3, 5]:
                emit(
                    f"round_to({dec_lit(v)}, {places}, {r})",
                    f"{quantized(D(v), places, mode):f}",
                )
        # `round_to(m, places, r)`: money to a coarser unit, still printed
        # with every place of its currency.
        coarse = {
            "EUR": (["12.50", "13.50", "-12.50", "-13.50", "12.49", "12.51", "12.34", "12.35", "12.45", "-12.45", "0.05", "-0.05", "0.00"], [0, 1, 2]),
            "KWD": (["1.235", "1.245", "-1.235", "1.500", "2.500", "-2.500", "0.050", "0.150"], [0, 1, 2, 3]),
            "JPY": (["5", "-5", "0"], [0]),
        }
        for code, (values, all_places) in coarse.items():
            for v in values:
                for places in all_places:
                    rounded = quantized(D(v), places, mode)
                    # Padding back to the currency's places is exact.
                    padded = quantized(rounded, PLACES[code], decimal.ROUND_HALF_EVEN)
                    assert padded == rounded
                    emit(f"round_to({money_lit(v, code)}, {places}, {r})", money_text(padded, code))


if __name__ == "__main__":
    main()
