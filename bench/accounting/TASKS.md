# Pilot tasks: specs, signatures, hidden tests

Expected values come from the Python reference (`ref.py`). An independent SARFAR reference (`ref.sfr`) gives the same result on every case (`harness.py check-refs`).

---

## t01_invoice_vat

Compute the net, VAT and gross totals of an invoice.

Each line has a quantity (a whole number; negative for a credit line), a unit price in the invoice's currency, a discount in percent (0 to 100, may have decimals such as 12.5), and a VAT rate in whole percent (such as 0, 7, 19).

Rules:
1. Line net = quantity × unit price × (100 − discount) / 100, rounded to the currency's minor unit.
2. Group the lines by VAT rate. For each rate, add up the line nets of that rate (already rounded), then compute that rate's VAT = rate total × rate / 100, rounded to the currency's minor unit. VAT is computed once per rate, never per line.
3. Invoice net = sum of all line nets. Invoice VAT = sum of the per-rate VAT amounts. Gross = net + VAT.
4. An invoice with no lines has net, VAT and gross all zero.

Rounding: always to the currency's minor unit, with halves rounded away from zero (2.345 → 2.35, −2.345 → −2.35, 0.5 JPY → 1 JPY).
Minor units: EUR and USD have 2 decimal places, JPY has 0. Every amount in the input is already a valid amount of the invoice's currency.

### Examples
Example 1, currency EUR:
- 2 × 10.00, discount 0, VAT 19
- 1 × 5.50, discount 10, VAT 7

Result: net 24.95, VAT 4.15, gross 29.10.
(Line nets are 20.00 and 4.95. VAT at 19% is 3.80, and VAT at 7% is 0.3465, which rounds to 0.35.)

Example 2, currency JPY, no lines: net 0, VAT 0, gross 0.

**SARFAR declarations**

```sfr
struct Line {
    qty: int,
    unit_price: money,
    discount_pct: decimal,
    vat_rate: int
}

struct Totals {
    net: money,
    vat: money,
    gross: money
}

// Every unit_price is in `currency`. Return all three totals in `currency`.
invoice_totals(lines: [Line], currency: string) -> Totals {
    // your code
}
```

**Python declarations**

```python
from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Line:
    qty: int
    unit_price: Decimal
    discount_pct: Decimal
    vat_rate: int


def invoice_totals(lines: list[Line], currency: str) -> tuple[Decimal, Decimal, Decimal]:
    """Every unit_price is in `currency`. Return (net, vat, gross)."""
    ...
```

**Hidden tests** (the model never sees these)

| # | what it checks | input | expected |
|---|---|---|---|
| 1 | VAT per rate, not per line (3 x 0.99 at 19%) | EUR: 1 × 0.99, −0%, VAT 19%; 1 × 0.99, −0%, VAT 19%; 1 × 0.99, −0%, VAT 19% | net 2.97, VAT 0.56, gross 3.53 |
| 2 | line net exactly half a cent: 0.05 at 50% = 0.025 -> 0.03 | EUR: 1 × 0.05, −50%, VAT 0% | net 0.03, VAT 0.00, gross 0.03 |
| 3 | VAT exactly half a cent, even digit (0.50 x 5% = 0.025 -> 0.03) | EUR: 1 × 0.50, −0%, VAT 5% | net 0.50, VAT 0.03, gross 0.53 |
| 4 | 100% discount | EUR: 3 × 49.99, −100%, VAT 19% | net 0.00, VAT 0.00, gross 0.00 |
| 5 | credit lines only | EUR: -1 × 19.99, −0%, VAT 19%; -2 × 5.00, −0%, VAT 7% | net -29.99, VAT -4.50, gross -34.49 |
| 6 | negative half cent rounds away from zero | EUR: -1 × 0.05, −50%, VAT 0% | net -0.03, VAT 0.00, gross -0.03 |
| 7 | negative VAT half cent at even digit (-0.50 x 5%) | EUR: -1 × 0.50, −0%, VAT 5% | net -0.50, VAT -0.03, gross -0.53 |
| 8 | credit cancels a sale at the same rate | EUR: 2 × 12.34, −0%, VAT 19%; -2 × 12.34, −0%, VAT 19%; 1 × 1.00, −0%, VAT 7% | net 1.00, VAT 0.07, gross 1.07 |
| 9 | decimal discount 12.5% | EUR: 3 × 19.99, −12.5%, VAT 19% | net 52.47, VAT 9.97, gross 62.44 |
| 10 | JPY with discount (0 places) | JPY: 3 × 333, −15%, VAT 10% | net 849, VAT 85, gross 934 |
| 11 | JPY half yen: 1 at 50% = 0.5 -> 1 | JPY: 1 × 1, −50%, VAT 0% | net 1, VAT 0, gross 1 |
| 12 | JPY VAT half yen: 25 x 10% = 2.5 -> 3 | JPY: 1 × 25, −0%, VAT 10% | net 25, VAT 3, gross 28 |
| 13 | USD, three rates, mixed | USD: 7 × 3.33, −0%, VAT 0%; 2 × 14.95, −5%, VAT 7%; 1 × 199.00, −33.3%, VAT 19%; 4 × 0.15, −0%, VAT 19% | net 185.05, VAT 27.32, gross 212.37 |
| 14 | large quantity | EUR: 1000000 × 12345.67, −2.5%, VAT 19% | net 12037028250.00, VAT 2287035367.50, gross 14324063617.50 |
| 15 | only zero rate | EUR: 5 × 2.20, −0%, VAT 0% | net 11.00, VAT 0.00, gross 11.00 |
| 16 | many small lines at 7% where per-line rounding differs | EUR: 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7%; 1 × 0.07, −0%, VAT 7% | net 0.70, VAT 0.05, gross 0.75 |

---

## t02_allocate

Split a payment `total` (in EUR, so always 2 decimal places) into one part per weight, in proportion to whole-number weights, so that the parts add up **exactly** to `total`.

Rules:
1. Work in cents. Each part first gets the whole number of cents of its exact share: total × weight / sum of weights, rounded toward zero.
2. The cents left over are handed out one each to the parts whose exact shares had the largest fractional remainders. When two remainders are equal, the earlier part (lower position) gets the cent first.
3. A part whose weight is 0 always gets 0.
4. A negative total (a refund) is split the same way as its absolute value, and then every part is negated. A total of 0 gives all zeros.
5. It is an error if there are no weights, if any weight is negative, or if all weights are 0.

### Examples
Example 1: total 100.00, weights [1, 1, 1] gives [33.34, 33.33, 33.33].
Example 2: total 50.00, weights [] is an error.

**SARFAR declarations**

```sfr
// `total` is always in EUR. Return Result.Err with any message for an error.
allocate_payment(total: money, weights: [int]) -> Result[[money], string] {
    // your code
}
```

**Python declarations**

```python
from decimal import Decimal


def allocate_payment(total: Decimal, weights: list[int]) -> list[Decimal]:
    """`total` is an amount in EUR with 2 decimal places. Raise ValueError for an error."""
    ...
```

**Hidden tests** (the model never sees these)

| # | what it checks | input | expected |
|---|---|---|---|
| 1 | one cent three ways | 0.01 by [1, 1, 1] | [0.01, 0, 0] |
| 2 | two cents three ways: tie goes to earlier parts | 0.02 by [1, 1, 1] | [0.01, 0.01, 0] |
| 3 | 1.00 by 1:2 | 1.00 by [1, 2] | [0.33, 0.67] |
| 4 | zero weight gets nothing | 0.01 by [0, 1, 1] | [0, 0.01, 0] |
| 5 | all zero weights | 10.00 by [0, 0] | error |
| 6 | negative weight | 10.00 by [-1, 2] | error |
| 7 | refund three ways | -100.00 by [1, 1, 1] | [-33.34, -33.33, -33.33] |
| 8 | refund 3:2 | -0.05 by [3, 2] | [-0.03, -0.02] |
| 9 | zero total | 0.00 by [1, 2] | [0, 0] |
| 10 | single weight | 123.45 by [5] | [123.45] |
| 11 | remainders 6/7, 6/7, 2/7: the two small parts get the cents | 10.00 by [1, 1, 5] | [1.43, 1.43, 7.14] |
| 12 | 10.01 by 5:3:2 | 10.01 by [5, 3, 2] | [5.01, 3, 2] |
| 13 | tie between later parts | 0.04 by [3, 1, 1, 1] | [0.02, 0.01, 0.01, 0] |
| 14 | seven parts of a prime | 1000.03 by [1, 2, 3, 4, 5, 6, 7] | [35.71, 71.43, 107.15, 142.86, 178.58, 214.29, 250.01] |
| 15 | large total | 98765432.10 by [17, 29, 54] | [16790123.46, 28641975.31, 53333333.33] |

---

## t03_approvals

Decide who must approve an expense. The thresholds are in EUR.

Rules:
1. Convert the amount to EUR: EUR amount = amount × rate, where `rates` maps a currency code to the number of EUR one unit of that currency is worth. Round the EUR amount to cents (2 places), with halves rounded away from zero, **before** comparing it with any threshold.
2. An amount already in EUR needs no rate: use 1, and ignore any "EUR" entry in `rates`.
3. Approvers, always in this order:
   - EUR amount below 500.00: ["manager"]
   - from 500.00 up to and including 5000.00: ["manager", "finance"]
   - above 5000.00: ["manager", "finance", "cfo"]
4. It is an error if the amount is zero or negative, if the currency is not EUR and has no entry in `rates`, or if the rate to be used is zero or negative. Never guess a rate.

Currencies have these minor units: EUR, USD and GBP have 2 decimal places, JPY has 0, KWD has 3. Every input amount is already a valid amount in its currency.

### Examples
Example 1: 120.00 EUR, rates {} gives ["manager"].
Example 2: 1000.00 USD, rates {"USD": 0.92} gives ["manager", "finance"] (920.00 EUR).

**SARFAR declarations**

```sfr
// Return Result.Err with any message for an error.
approvers(expense: money, rates: Map[string, decimal]) -> Result[[string], string] {
    // your code
}
```

**Python declarations**

```python
from decimal import Decimal


def approvers(amount: Decimal, currency: str, rates: dict[str, Decimal]) -> list[str]:
    """Raise ValueError for an error."""
    ...
```

**Hidden tests** (the model never sees these)

| # | what it checks | input | expected |
|---|---|---|---|
| 1 | exactly 500.00 EUR | 500.00 EUR, rates {} | [manager, finance] |
| 2 | 499.99 EUR | 499.99 EUR, rates {} | [manager] |
| 3 | exactly 5000.00 EUR | 5000.00 EUR, rates {} | [manager, finance] |
| 4 | 5000.01 EUR | 5000.01 EUR, rates {} | [manager, finance, cfo] |
| 5 | unrounded 499.995 rounds up to 500.00 | 80000 JPY, rates {"JPY": "0.0062499375"} | [manager, finance] |
| 6 | unrounded 5000.005 rounds to 5000.01 (half-even would give 5000.00) | 800000 JPY, rates {"JPY": "0.00625000625"} | [manager, finance, cfo] |
| 7 | missing rate | 10.00 GBP, rates {"USD": "0.92"} | error |
| 8 | zero amount | 0.00 EUR, rates {} | error |
| 9 | negative amount | -50.00 EUR, rates {} | error |
| 10 | zero rate | 10.00 USD, rates {"USD": "0"} | error |
| 11 | EUR entry in rates is ignored | 600.00 EUR, rates {"EUR": "2"} | [manager, finance] |
| 12 | KWD, 3 places | 1700.000 KWD, rates {"KWD": "2.98"} | [manager, finance, cfo] |
| 13 | tiny amount | 1 JPY, rates {"JPY": "0.0061"} | [manager] |
| 14 | large amount | 999999999.99 USD, rates {"USD": "0.92"} | [manager, finance, cfo] |
| 15 | negative rate | 10.00 USD, rates {"USD": "-0.92"} | error |

