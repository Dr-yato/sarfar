# The two cards of round 5, side by side

`sarfar-0.91.md` (18,032 bytes) and `python-5.md` (14,055 bytes) are what a model reads before it writes a
program. The rule for both: a general hint about reading data, about rounding, about dates, or about given
rules stands in both or in neither, and neither card names a mistake to expect in a task. The SARFAR card
is longer because the model knows Python from its training and SARFAR only from the card.

Every sample and statement is run; the headings of the last section say by what.

| Topic | `sarfar-0.91.md` | `python-5.md` | Where they differ, and why |
|---|---|---|---|
| Syntax, collections, strings | Taught from the start: functions, structs, enums, `match`, closures, the built-ins | One line each | The model knows Python |
| Who owns a value | What moves, what is copied, what a function leaves to its caller, `&mut` | Assigning shares the same list; how to copy | Different rules, both stated as facts |
| Order of keys | In key order | In order of insertion; `sorted(d)` | Different behaviour |
| Exact numbers | `decimal`; does not mix with `int` | `Decimal`; built from a string, never from a `float`, never `float` for money | SARFAR's `decimal` cannot come from a float, so there is nothing to warn of |
| Precision | A product past 18 places stops | 28 digits, how to raise it, what `/` and `quantize` do at the limit | Different limits |
| Integer division, remainder | Toward zero | `//` toward negative infinity; `%` differs for `int` and `Decimal` | Different behaviour |
| Rounding modes | Seven, by name, with the direction of ties | The same seven, by their Python names, and the default | SARFAR has no default |
| A rate, a fraction, a quotient of money | `mul`, `div`, `prorate`: exact, rounded once; for a share `prorate`, not `ratio` first | Multiply, `quantize` once; for a fraction multiply first, divide last, not a quotient first | The same hint, as a function and as an expression |
| Currencies | `money[EUR]`; mixing does not compile or stops | No money type: track the currency yourself; mixing is no error unless checked. Minor units of the same five currencies | Python has no such type; the card says so |
| Parts that add up | `split` (three ways to place the left-over cents), `allocate` (largest remainder) | The same three ways in words, and `allocate` written out | Built in on one side, code to copy on the other. Same results on 400 random amounts |
| Conversion | `convert`, `convert_div`, what the rate means | Multiply or divide, what the rate means, `quantize` to the new currency | The same |
| Months and years | `add_months` with `MonthEnd.Clamp` or `Reject`; `months_between` | `add_months` written out (the last day of a short month); whole months in one sentence | Same results on 600 random dates. `Reject` has no counterpart: no hint is lost |
| Interest days | Four conventions by name | Actual, 30E/360, and the bond basis as formulas | The fourth, 30/360 US with its February rules, is not written out in Python. If a task needs it, this row has to change |
| Rules in the declarations | `invariant`, `requires`, `ensures`, `result`: when each is checked, what happens then | `__post_init__`, `check_request`, `check_result`: the same questions, with the same sample | The same section on both sides |
| Assigning a field later | The `invariant` is checked again; change two fields in one step; no `&mut` loan of a field | `__post_init__` does not run again; `replace` and `frozen=True` do check or refuse | Different behaviour, both stated |
| A rule that a computed value breaks | Always an error of the program | `CheckFailed` is one; a `ValueError` of `__post_init__` looks like a refusal wherever the value came from | Different behaviour, both stated. It can help Python: a request that had to be refused counts as refused |
| How to refuse | `Result.Err`; a broken `ensures` is not a refusal and cannot be caught | `ValueError`; a failed check of the result is not a refusal and is not caught; which common errors are not `ValueError`s | The list is needed only where any function may raise |
| Given rules stay | Keep them as they are; own ones are allowed | The same sentence | |
| Reading the document | What the decoder refuses, item by item, before the function runs | What `json.loads` and a dataclass let through, item by item, and a full sample that refuses it | The language does it on one side, code on the other. The Python sample is complete, so that a program can copy it |
| Unknown, missing, repeated key; `null` | Refused; an `Option` may be left out or `null` | The sample refuses them; an optional field may be left out or `null` | |
| `"2"`, `2.0`, `true` for a whole number | Refused | The sample refuses them; why `type` and not `isinstance` | |
| **A JSON number where a string is declared** | **Says that a `decimal` and an `amount` are read from a number too, exactly** | Says that `Decimal(v)` does not notice it; the sample refuses it | The card states what 0.91.1 does. A program cannot see the difference after decoding, so a hint would not help. The tests count it against SARFAR (PLAN-ROUND5.md) |
| `"abc"`, `"NaN"`, `" 1"`, `"+1"`, `"1_000"` | Refused | `Decimal` accepts all but the first, whose error is no `ValueError`; the sample refuses them with one | |
| `"1e2"` | Read as `100` | The sample refuses it | The stricter reading for Python, since `"19.99"` is the declared form. A test on this would count against SARFAR |
| A third decimal | `19.999` EUR refused, `19.990` read as `19.99` | How to find it; the sample does the same | |
| Another currency, a fixed set of strings | Refused by the type | Compare and raise; the sample does it for the currency | |
| Dates in another form | Refused | `fromisoformat` accepts two of them; the sample refuses them | |
| Writing the result | Written by the language: places kept, no negative zero | `str` after `quantize`, `isoformat`, no `float`, exponent form, negative zero | Only Python programs write JSON themselves |
| Text not to be shown | `secret[string]`, `mask` | Keep it out of results and errors; show the last four characters | SARFAR has a type for it |

## Taken out of the SARFAR card

- "Work out each date of a schedule from the start date, not from the previous date." This is advice for an
  accounting task, not about the language. It is in neither card.
- "To take a fraction of an amount of money use `prorate`, not a quotient computed first" stood there twice;
  once is left (at `ratio`), and the Python card has the same advice once.

## Samples

The two larger samples are the same on both sides: `Loan` and `plan` for the rules, `Line` and
`invoice_totals` for the document. The invoice comes from the 0.78 card. It rounds the tax of each line
half up, on both sides alike.

## What was run

- `check_card.py cards/sarfar-0.91.md`: the SARFAR samples and statements on the frozen binary.
- `cards/checks/python-5.py`: the Python samples and statements.
- `cards/checks/across.py`: the samples of both cards on the same documents, the functions of the Python
  card against SARFAR's built-ins, and `library.sfr` and `library.py`, one made-up task that is not about
  accounting, written from each card.
