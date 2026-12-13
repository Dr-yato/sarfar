# Benchmark tasks: tickets, declarations, hidden tests

Expected values come from the Python reference (`ref.py`). An independently written SARFAR reference (`ref.sfr`) gives the same result on every case (`harness.py check-refs`). Hidden tests are never shown to the model.

# Main suite (real-ticket style)

---

## t04_cash_application

**From:** Accounts Receivable

Some customers pay without telling us which invoices the money is for. Today we apply these payments by hand. Please have the system do it the way we do it:

- Use up any credit notes the customer has open first, together with the payment.
- Then settle invoices oldest first, by invoice date. If two invoices have the same date, the one with the lower number goes first.
- Many of our invoices have early-payment terms such as "2% within 10 days" (`discount_pct` and `discount_days`; 0 means no discount). If the payment arrives in time, the customer may take the discount, so the invoice is settled by paying the rest.
- If there is not enough left to settle an invoice, put what is left on it as a part payment. A part payment does not earn the discount.
- Anything left over stays on the customer's account.

All amounts are in EUR. Round cents the usual commercial way.

For each invoice that money was applied to, return its number, the amount applied, and the discount granted, in the order they were applied. Then return the amount left on the account. Do not list invoices that received nothing.

### Examples
Example 1. Payment of 1,000.00 on 2025-03-15:
- invoice 101, 2025-03-01, 600.00, no discount;
- invoice 102, 2025-03-10, 400.00, 2% within 10 days.

Result: 101 applied 600.00, discount 0.00; 102 applied 392.00, discount 8.00; 8.00 left on account.

Example 2. Payment of 300.00 on 2025-03-15:
- invoice 101, 2025-03-01, 600.00, no discount.

Result: 101 applied 300.00, discount 0.00; 0.00 left on account.

**SARFAR declarations**

```sfr
struct OpenItem {
    number: int,
    kind: string,          // "invoice" or "credit_note"
    date: string,          // "YYYY-MM-DD"
    amount: money,         // EUR, always positive (also for a credit note)
    discount_pct: decimal, // 0 for no discount; always 0 on a credit note
    discount_days: int
}

struct Applied {
    number: int,
    applied: money,
    discount: money
}

struct Application {
    lines: [Applied],
    left_on_account: money
}

// `payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD".
apply_payment(payment: money, payment_date: string, items: [OpenItem]) -> Application {
    // your code
}
```

**Python declarations**

```python
from dataclasses import dataclass
from decimal import Decimal


@dataclass
class OpenItem:
    number: int
    kind: str               # "invoice" or "credit_note"
    date: str               # "YYYY-MM-DD"
    amount: Decimal         # EUR, always positive (also for a credit note)
    discount_pct: Decimal   # 0 for no discount; always 0 on a credit note
    discount_days: int


@dataclass
class Applied:
    number: int
    applied: Decimal
    discount: Decimal


@dataclass
class Application:
    lines: list[Applied]
    left_on_account: Decimal


def apply_payment(payment: Decimal, payment_date: str, items: list[OpenItem]) -> Application:
    """`payment` is in EUR and positive; `payment_date` is "YYYY-MM-DD"."""
    ...
```

**Rules checked** (not shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Open credit notes are added to the payment, and the combined funds settle the invoices. | Ticket ("use up any credit notes … together with the payment") | No. Using credits on the oldest invoices first or alongside the cash gives the same output, because the output does not separate cash from credit. |
| R2 | Invoices are settled oldest invoice date first. On the same date, the lower number goes first. | Ticket | No |
| R3 | A discount is allowed when the payment date is no more than `discount_days` calendar days after the invoice date, so the last day counts. | Standard practice for "2% within 10 days" (2/10 net 30). | **Flag: yes.** Some read "within 10 days" as fewer than 10 days, and some count from the day the invoice was received. One hidden test sits exactly on day 10. |
| R4 | Discount = invoice amount × percent, rounded to the cent half away from zero. | Ticket ("the usual commercial way" means commercial rounding, half up) | Mild. A reader used to banker's rounding might use half-even. One hidden test depends on it. |
| R5 | The discount is taken on the invoice's full amount. | Standard practice: a cash discount applies to the invoice total. | No. Only one amount is given. |
| R6 | When the funds cover the amount less the discount, the invoice is settled: applied = amount − discount. | Ticket | No |
| R7 | When the funds cannot settle the oldest open invoice, all remaining funds go on it as a part payment, with no discount, and nothing goes to later invoices. | Ticket ("put what is left on it"; "a part payment does not earn the discount") | No. Skipping to a later, smaller invoice would contradict "oldest first". |
| R8 | A late payment gets no discount, so the full amount is needed to settle. | Ticket and R3 | No |
| R9 | Funds left after all invoices stay on account, including any unused credit. | Ticket | No |
| R10 | An invoice that receives nothing is not listed. | Ticket | No |
| R11 | Days are calendar days: leap years, month ends and year ends. | Standard practice | No |


**Hidden tests**

| # | what it checks | rules | input | expected |
|---|---|---|---|---|
| 1 | invoices given out of order are paid oldest first | R2, R9 | pay 500.00 on 2025-05-20: inv 7 2025-05-02 300.00; inv 5 2025-04-15 150.00 | inv 5: applied 150.00, discount 0; inv 7: applied 300.00, discount 0; left 50.00 |
| 2 | same date: lower number first; the second is part-paid | R2, R7 | pay 100.00 on 2025-01-20: inv 12 2025-01-10 80.00; inv 11 2025-01-10 80.00 | inv 11: applied 80.00, discount 0; inv 12: applied 20.00, discount 0; left 0 |
| 3 | paid on day 5 of 2%/10: discount taken | R3, R4, R6, R9 | pay 1000.00 on 2025-06-06: inv 1 2025-06-01 1000.00 2%/10d | inv 1: applied 980.00, discount 20.00; left 20.00 |
| 4 | paid on day 10 exactly: still in time | R3 | pay 980.00 on 2025-06-11: inv 1 2025-06-01 1000.00 2%/10d | inv 1: applied 980.00, discount 20.00; left 0.00 |
| 5 | paid on day 11: no discount, so 980.00 is only a part payment | R3, R7, R8 | pay 980.00 on 2025-06-12: inv 1 2025-06-01 1000.00 2%/10d | inv 1: applied 980.00, discount 0; left 0 |
| 6 | in time but not enough for the discounted amount: part payment, no discount | R7 | pay 900.00 on 2025-06-04: inv 1 2025-06-01 1000.00 2%/10d | inv 1: applied 900.00, discount 0; left 0 |
| 7 | a credit note is pooled with the payment | R1 | pay 200.00 on 2025-02-01: credit 9 2025-01-15 50.00; inv 8 2025-01-20 250.00 | inv 8: applied 250.00, discount 0; left 0.00 |
| 8 | credit notes larger than the invoices: the rest stays on account | R1, R9 | pay 100.00 on 2025-02-01: credit 3 2025-01-05 300.00; inv 4 2025-01-10 150.00 | inv 4: applied 150.00, discount 0; left 250.00 |
| 9 | discount 2% of 100.25 = 2.005 rounds to 2.01 (half-even gives 2.00 and a part payment) | R4, R6 | pay 98.24 on 2025-07-03: inv 20 2025-07-01 100.25 2%/10d | inv 20: applied 98.24, discount 2.01; left 0.00 |
| 10 | leap year: 2024-02-20 to 2024-03-02 is 11 days, so no discount | R11, R3, R8 | pay 1000.00 on 2024-03-02: inv 30 2024-02-20 1000.00 2%/10d | inv 30: applied 1000.00, discount 0; left 0.00 |
| 11 | across a year end: 2024-12-28 to 2025-01-07 is 10 days | R11, R3 | pay 490.00 on 2025-01-07: inv 40 2024-12-28 500.00 2%/10d | inv 40: applied 490.00, discount 10.00; left 0.00 |
| 12 | no invoices: everything stays on account | R9, R10 | pay 75.00 on 2025-04-01: no items | left 75.00 |
| 13 | money runs out exactly: the next invoice is not listed | R10 | pay 400.00 on 2025-04-01: inv 50 2025-03-01 400.00; inv 51 2025-03-05 100.00 | inv 50: applied 400.00, discount 0; left 0.00 |
| 14 | late, in-time 3%/14, and no-discount invoices in one payment | R2, R3, R6, R7, R8 | pay 2000.00 on 2025-09-30: inv 33 2025-09-25 700.00; inv 31 2025-09-01 500.00 2%/10d; inv 32 2025-09-20 1000.00 3%/14d | inv 31: applied 500.00, discount 0; inv 32: applied 970.00, discount 30.00; inv 33: applied 530.00, discount 0; left 0 |
| 15 | a credit note makes the discounted amount reachable | R1, R6 | pay 450.00 on 2025-08-05: inv 60 2025-08-01 500.00 2%/10d; credit 61 2025-07-30 40.00 | inv 60: applied 490.00, discount 10.00; left 0.00 |

---

## t05_vat_treatment

**From:** Finance

We are a German company selling physical goods, which we ship from our warehouse in Germany. The invoicing tool currently charges German VAT on every invoice, and that is wrong for some customers. Please fix the VAT calculation:

- **Customers in Germany:** normal German VAT, of course.
- **Business customers in another EU country** who give us their VAT ID: reverse charge.
- **Private customers in other EU countries** (no VAT ID): we are below the OSS threshold, so normal German VAT.
- **Customers outside the EU:** export delivery.

Our goods are either standard-rated (19%) or reduced-rated (7%; books and food). Shipping is charged once per invoice and follows the goods it ships. On an invoice with both kinds of goods, split the shipping between the two rates in proportion to the net value of the goods. Work out each part to the cent, rounding down, and give any cent left over to the part with the larger goods value.

VAT is calculated per rate on the invoice totals, and rounded commercially to the cent.

Return:
- the treatment: `GERMAN_VAT` (German VAT charged), `REVERSE_CHARGE`, or `EXPORT`;
- the net amount at 19%, at 7%, and at 0% (no German VAT charged);
- the VAT at 19% and at 7%;
- the total net, the total VAT, and the gross.

All amounts are in EUR. Country codes are ISO 3166 alpha-2 (`DE`, `FR`, `CH`, …).

### Examples
Example 1. Country DE, no VAT ID; goods 100.00 standard and 50.00 reduced; no shipping.

Result: GERMAN_VAT. Net 100.00 at 19%, 50.00 at 7%, 0.00 at 0%. VAT 19.00 and 3.50. Totals: net 150.00, VAT 22.50, gross 172.50.

Example 2. Country AT, VAT ID ATU12345678; goods 200.00 standard; shipping 10.00.

Result: REVERSE_CHARGE. Net 0.00 at 19%, 0.00 at 7%, 210.00 at 0%. VAT 0.00 and 0.00. Totals: net 210.00, VAT 0.00, gross 210.00.

**SARFAR declarations**

```sfr
struct InvoiceLine {
    net: money,       // EUR
    category: string  // "standard" or "reduced"
}

struct VatResult {
    treatment: string,
    net_19: money,
    net_7: money,
    net_0: money,
    vat_19: money,
    vat_7: money,
    net: money,
    vat: money,
    gross: money
}

// `country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
// gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
// (possibly 0). Every amount in the result is in EUR.
vat_invoice(country: string, vat_id: string, lines: [InvoiceLine], shipping: money) -> VatResult {
    // your code
}
```

**Python declarations**

```python
from dataclasses import dataclass
from decimal import Decimal


@dataclass
class InvoiceLine:
    net: Decimal      # EUR
    category: str     # "standard" or "reduced"


@dataclass
class VatResult:
    treatment: str
    net_19: Decimal
    net_7: Decimal
    net_0: Decimal
    vat_19: Decimal
    vat_7: Decimal
    net: Decimal
    vat: Decimal
    gross: Decimal


def vat_invoice(country: str, vat_id: str, lines: list[InvoiceLine], shipping: Decimal) -> VatResult:
    """`country` is the customer's ISO 3166 alpha-2 code. `vat_id` is "" when the customer
    gave none; a non-empty one has already been validated. `shipping` is a net EUR amount
    (possibly 0). Every amount in the result is in EUR."""
    ...
```

**Rules checked** (not shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | A customer in Germany pays German VAT whether or not it gives a VAT ID. | Standard practice: a domestic B2B supply is not reverse charge (§13b UStG does not cover ordinary goods). | No, but it is a classic trap. |
| R2 | A customer in another EU member state with a VAT ID is reverse charge: no VAT, and everything, shipping included, is net at 0%. | Ticket, and standard practice for intra-community supplies | No |
| R3 | A customer in another EU member state without a VAT ID pays German VAT. | Ticket (below the OSS threshold) | No |
| R4 | A customer outside the EU is an export: no VAT, everything at 0%, and a VAT ID makes no difference. EU membership is the 27 member states: CH, NO and GB are outside, and GR is inside. | Ticket and general knowledge | No. Northern Ireland (XI), which is treated as EU for goods, is not tested. |
| R5 | Standard-rated goods are at 19% and reduced-rated goods at 7%. | Ticket | No |
| R6 | Shipping follows the goods: all at 19% if every line is standard, and all at 7% if every line is reduced. | Ticket (shipping is an ancillary supply that shares the main supply's treatment) | No |
| R7 | On mixed invoices, each shipping part = shipping × that rate's goods / all goods, rounded down to the cent. Any cent left over goes to the rate with the larger goods value. | Ticket, explicitly | Only on a tie in goods value, which the ticket does not cover, so no test has one. The largest-remainder method and ordinary rounding both give different results from this rule in one test; the ticket is explicit there. |
| R8 | VAT for each rate = that rate's net total × rate, rounded to the cent half away from zero, once per rate and not per line. | Ticket ("per rate on the invoice totals", "commercially") | Mild: "commercially" means half up. Banker's rounding would fail one test. |
| R9 | Net = sum of the three buckets, VAT = VAT at 19% + VAT at 7%, and gross = net + VAT. | Ticket | No |


**Hidden tests**

| # | what it checks | rules | input | expected |
|---|---|---|---|---|
| 1 | German customer with a VAT ID still pays German VAT | R1, R6, R8 | DE, VAT ID "DE123456789": 100.00 standard; shipping 5.95 | GERMAN_VAT; net 19/7/0: 105.95 / 0.00 / 0.00; VAT 19/7: 20.13 / 0.00; net 105.95, VAT 20.13, gross 126.08 |
| 2 | French private customer: German VAT; shipping follows reduced-rate goods | R3, R6, R8 | FR, VAT ID "": 30.00 reduced; shipping 4.90 | GERMAN_VAT; net 19/7/0: 0.00 / 34.90 / 0.00; VAT 19/7: 0.00 / 2.44; net 34.90, VAT 2.44, gross 37.34 |
| 3 | French business customer with VAT ID: reverse charge | R2 | FR, VAT ID "FR12345678901": 120.00 standard; 80.00 reduced; shipping 6.00 | REVERSE_CHARGE; net 19/7/0: 0.00 / 0.00 / 206.00; VAT 19/7: 0.00 / 0.00; net 206.00, VAT 0.00, gross 206.00 |
| 4 | Greece is in the EU (VAT ID prefix EL) | R2, R4 | GR, VAT ID "EL123456789": 500.00 standard; shipping 0.00 | REVERSE_CHARGE; net 19/7/0: 0.00 / 0.00 / 500.00; VAT 19/7: 0.00 / 0.00; net 500.00, VAT 0.00, gross 500.00 |
| 5 | Switzerland: export, even with a VAT number | R4 | CH, VAT ID "CHE-123.456.789": 250.00 standard; shipping 15.00 | EXPORT; net 19/7/0: 0.00 / 0.00 / 265.00; VAT 19/7: 0.00 / 0.00; net 265.00, VAT 0.00, gross 265.00 |
| 6 | Norway is in the EEA but not the EU: export | R4 | NO, VAT ID "": 99.00 reduced; shipping 0.00 | EXPORT; net 19/7/0: 0.00 / 0.00 / 99.00; VAT 19/7: 0.00 / 0.00; net 99.00, VAT 0.00, gross 99.00 |
| 7 | United Kingdom after Brexit: export | R4 | GB, VAT ID "GB123456789": 75.00 standard; shipping 7.50 | EXPORT; net 19/7/0: 0.00 / 0.00 / 82.50; VAT 19/7: 0.00 / 0.00; net 82.50, VAT 0.00, gross 82.50 |
| 8 | United States, no VAT ID: export | R4 | US, VAT ID "": 42.00 standard; shipping 0.00 | EXPORT; net 19/7/0: 0.00 / 0.00 / 42.00; VAT 19/7: 0.00 / 0.00; net 42.00, VAT 0.00, gross 42.00 |
| 9 | mixed goods, shipping splits evenly into 6.00 / 2.00 | R6, R7, R8 | DE, VAT ID "": 300.00 standard; 100.00 reduced; shipping 8.00 | GERMAN_VAT; net 19/7/0: 306.00 / 102.00 / 0.00; VAT 19/7: 58.14 / 7.14; net 408.00, VAT 65.28, gross 473.28 |
| 10 | mixed goods, the left-over cent goes to the standard part (6.67 / 3.33) | R7 | DE, VAT ID "": 200.00 standard; 100.00 reduced; shipping 10.00 | GERMAN_VAT; net 19/7/0: 206.67 / 103.33 / 0.00; VAT 19/7: 39.27 / 7.23; net 310.00, VAT 46.50, gross 356.50 |
| 11 | left-over cent goes to the larger goods value even when the other part's remainder is bigger (0.05 / 0.02) | R7 | DE, VAT ID "": 600.00 standard; 400.00 reduced; shipping 0.07 | GERMAN_VAT; net 19/7/0: 600.05 / 400.02 / 0.00; VAT 19/7: 114.01 / 28.00; net 1000.07, VAT 142.01, gross 1142.08 |
| 12 | VAT halves round up: 1.50 x 19% = 0.285 -> 0.29 and 1.50 x 7% = 0.105 -> 0.11 | R8 | DE, VAT ID "": 1.50 standard; 1.50 reduced; shipping 0.00 | GERMAN_VAT; net 19/7/0: 1.50 / 1.50 / 0.00; VAT 19/7: 0.29 / 0.11; net 3.00, VAT 0.40, gross 3.40 |
| 13 | VAT per rate on the total, not per line (3 x 0.33 at 19%) | R8 | DE, VAT ID "": 0.33 standard; 0.33 standard; 0.33 standard; shipping 0.00 | GERMAN_VAT; net 19/7/0: 0.99 / 0.00 / 0.00; VAT 19/7: 0.19 / 0.00; net 0.99, VAT 0.19, gross 1.18 |
| 14 | German customer, reduced goods only: shipping at 7% | R1, R6 | DE, VAT ID "": 19.90 reduced; 5.10 reduced; shipping 3.00 | GERMAN_VAT; net 19/7/0: 0.00 / 28.00 / 0.00; VAT 19/7: 0.00 / 1.96; net 28.00, VAT 1.96, gross 29.96 |
| 15 | Irish business customer, mixed goods and shipping: all at 0% | R2 | IE, VAT ID "IE1234567T": 310.00 standard; 90.00 reduced; shipping 12.00 | REVERSE_CHARGE; net 19/7/0: 0.00 / 0.00 / 412.00; VAT 19/7: 0.00 / 0.00; net 412.00, VAT 0.00, gross 412.00 |
| 16 | larger mixed invoice where the reduced goods are the larger part | R6, R7, R8 | DE, VAT ID "": 1234.56 standard; 2345.67 reduced; 99.99 standard; shipping 19.99 | GERMAN_VAT; net 19/7/0: 1341.79 / 2358.42 / 0.00; VAT 19/7: 254.94 / 165.09; net 3700.21, VAT 420.03, gross 4120.24 |

---

## t06_split_purchases

**From:** Internal Control

Policy PR-4 says every purchase request needs approval from the requester's manager. Requests over €1,000 also need Finance, and requests over €10,000 also need the CFO.

We have found people splitting one purchase into several small requests to stay under these limits. From now on, to decide which approvals a request needs, add it to the earlier requests by the same person to the same vendor from the last 30 days. Earlier requests keep the approvals they already had.

Requests can be in other currencies. Convert each request to EUR with the batch's rate for its currency (EUR per unit), rounded commercially to the cent, before adding anything up. If a request is in a currency we have no rate for, reject the whole batch so someone can fix the rates. Don't guess a rate.

The batch is in the order the requests were submitted: by date, and same-day requests in the order given. Return the approvals for each request, in the same order. Each list starts with `manager`, then `finance`, then `cfo`, as needed.

### Examples
Example 1. Rates: none.
- alice, vendor 7, 2025-03-01, EUR 800.00
- alice, vendor 7, 2025-03-05, EUR 300.00

Result: [manager]; [manager, finance]. The second request makes 1,100.00 with the first.

Example 2. Rates: none.
- bob, vendor 3, 2025-03-01, GBP 100.00

Result: an error, because there is no GBP rate.

**SARFAR declarations**

```sfr
struct Request {
    requester: string,
    vendor_id: int,
    date: string,   // "YYYY-MM-DD"
    amount: money   // any currency
}

// `rates` maps a currency code to EUR per unit. Return Result.Err with any message for an error.
approvals(requests: [Request], rates: Map[string, decimal]) -> Result[[[string]], string] {
    // your code
}
```

**Python declarations**

```python
from dataclasses import dataclass
from decimal import Decimal


@dataclass
class Request:
    requester: str
    vendor_id: int
    date: str        # "YYYY-MM-DD"
    amount: Decimal
    currency: str    # ISO 4217 code


def approvals(requests: list[Request], rates: dict[str, Decimal]) -> list[list[str]]:
    """`rates` maps a currency code to EUR per unit. Raise ValueError for an error."""
    ...
```

**Rules checked** (not shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Every request needs `manager`. | Ticket | No |
| R2 | A total strictly over 1,000.00 adds `finance`, and strictly over 10,000.00 adds `cfo`. Exactly 1,000.00 or 10,000.00 does not. | Ticket ("over €1,000") | Mild. "Over" normally means strictly more, but some policies mean "from". Two tests sit exactly on a limit. |
| R3 | The deciding total is this request plus the earlier requests by the same requester to the same vendor in the window. | Ticket | No |
| R4 | The window covers requests dated up to 30 calendar days before this one, so one exactly 30 days earlier counts and one 31 days earlier does not. | Ticket ("from the last 30 days") | **Flag: yes.** "The last 30 days" could also mean 29 days back plus today. One test sits exactly on day 30. |
| R5 | A same-day request earlier in the list counts. A later one never counts. | Ticket ("same-day requests in the order given") | No |
| R6 | Earlier requests keep their approvals and are not raised by later ones. | Ticket | No |
| R7 | Each request is converted to EUR at its rate and rounded half away from zero to the cent before anything is added. The rounded value is compared with the limits. | Ticket ("rounded commercially … before adding anything up") | No. One test depends on rounding before the comparison: 1,000.0032 rounds to 1,000.00, which is not over the limit. |
| R8 | EUR needs no rate. | Implied (the rate is EUR per unit) | No |
| R9 | A request in a currency with no rate rejects the whole batch, even when it is not the first request. | Ticket | No |
| R10 | A request by a different requester, or to a different vendor, is never added. | Ticket | No |
| R11 | Days are calendar days, so leap years count. | Standard practice | No |
| R12 | Each request looks back from its own date, so the window slides. | Ticket ("from the last 30 days", per request) | No |


**Hidden tests**

| # | what it checks | rules | input | expected |
|---|---|---|---|---|
| 1 | exactly 1,000.00 is not over the limit | R1, R2 | carol v1 2025-04-01 EUR 1000.00 | manager |
| 2 | 1,000.01 needs Finance | R2 | carol v1 2025-04-01 EUR 1000.01 | manager,finance |
| 3 | same person, same vendor, 3 days apart: the second needs Finance, the first keeps its approvals | R3, R6 | dan v5 2025-04-01 EUR 600.00; dan v5 2025-04-04 EUR 600.00 | manager | manager,finance |
| 4 | same person, different vendor: not added | R10 | dan v5 2025-04-01 EUR 600.00; dan v6 2025-04-04 EUR 600.00 | manager | manager |
| 5 | different person, same vendor: not added | R10 | dan v5 2025-04-01 EUR 600.00; erin v5 2025-04-04 EUR 600.00 | manager | manager |
| 6 | 31 days apart: not added | R4 | fay v2 2025-05-01 EUR 600.00; fay v2 2025-06-01 EUR 600.00 | manager | manager |
| 7 | exactly 30 days apart: added | R4 | fay v2 2025-05-01 EUR 600.00; fay v2 2025-05-31 EUR 600.00 | manager | manager,finance |
| 8 | three requests of 4,000.00: the third crosses 10,000.00 | R2, R3, R6 | gus v9 2025-06-01 EUR 4000.00; gus v9 2025-06-05 EUR 4000.00; gus v9 2025-06-10 EUR 4000.00 | manager,finance | manager,finance | manager,finance,cfo |
| 9 | a total of exactly 10,000.00 does not need the CFO | R2, R3 | gus v9 2025-06-01 EUR 6000.00; gus v9 2025-06-05 EUR 4000.00 | manager,finance | manager,finance |
| 10 | USD 1,086.96 x 0.92 = 1,000.0032 rounds to 1,000.00: no Finance | R7, R2 | hal v4 2025-07-01 USD 1086.96; rates {"USD": "0.92"} | manager |
| 11 | convert each request before adding: 500.01 + 500.00 = 1,000.01 (adding first gives 1,000.00) | R7, R3 | hal v4 2025-07-01 USD 1000.01; hal v4 2025-07-02 USD 999.99; rates {"USD": "0.5"} | manager | manager,finance |
| 12 | the window slides: the third request only adds the second | R12, R3, R6 | ida v8 2025-01-01 EUR 900.00; ida v8 2025-01-21 EUR 200.00; ida v8 2025-02-05 EUR 200.00 | manager | manager,finance | manager |
| 13 | leap year: 2024-01-31 to 2024-03-02 is 31 days, so not added | R11, R4 | jo v1 2024-01-31 EUR 800.00; jo v1 2024-03-02 EUR 300.00 | manager | manager |
| 14 | missing rate later in the batch rejects the whole batch | R9 | kim v1 2025-02-01 EUR 50.00; kim v1 2025-02-02 CHF 50.00; rates {"USD": "0.92"} | error |
| 15 | same-day requests: the earlier one counts for the later one only | R5, R6 | lee v3 2025-03-03 EUR 700.00; lee v3 2025-03-03 EUR 700.00 | manager | manager,finance |
| 16 | interleaved people, vendors and currencies | R3, R7, R10 | max v1 2025-08-01 EUR 400.00; nia v1 2025-08-02 GBP 500.00; max v2 2025-08-03 EUR 900.00; max v1 2025-08-04 USD 700.00; nia v1 2025-08-10 GBP 400.00; rates {"USD": "0.92", "GBP": "1.17"} | manager | manager | manager | manager,finance | manager,finance |

# Baseline suite (rules spelled out; reported separately)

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

**Hidden tests**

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

**Hidden tests**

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

**Hidden tests**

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

