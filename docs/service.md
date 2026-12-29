# A billing service, from an empty database to an AI agent (v0.92)

[`examples/billing`](../examples/billing) is a small service as a business has it: customers, products, invoices with tax, payments in parts, credit notes, refunds that a person approves, a list of what is overdue, and a monthly report. It is the first program here that uses all of it together: typed rows and transactions ([databases.md](databases.md)), contracts, money, dates, secrets, entries over HTTP and as tools ([serving.md](serving.md)), and approvals ([approvals.md](approvals.md)). This page goes through it from an empty database.

Every transcript is a real one. `scripts/test_databases.sh` starts a PostgreSQL of its own, runs the commands of this page on it in this order, and compares.

| File | Holds |
| --- | --- |
| [`schema.sql`](../examples/billing/schema.sql) | The tables, with what must hold whatever program writes |
| [`rights.sql`](../examples/billing/rights.sql) | What the service's own user may do to them |
| [`rules.sfr`](../examples/billing/rules.sfr) | What an amount is: tax for each line, credit notes, days late, the report. Reads and writes nothing, so its tests need no database |
| [`requests.sfr`](../examples/billing/requests.sfr) | A request that is sent twice is done one time; numbers without gaps |
| [`accounts.sfr`](../examples/billing/accounts.sfr) | The one line that takes an account number out of its `secret` |
| [`main.sfr`](../examples/billing/main.sfr) | The ten entries, and the SQL |
| [`tests.sfr`](../examples/billing/tests.sfr) | Tests of the entries on a real database, each rolled back |

## 1. The database

A person makes it, once. The service gets a user of its own, with the rights it needs:

```text
$ createuser --pwprompt clerk
$ createdb books && psql -q books -f schema.sql -f rights.sql
$ createdb books_test && psql -q books_test -f schema.sql -f rights.sql
$ (umask 077; cat > clerk.pw)       # the password again, for the grant
$ BOOKS='postgres://clerk@localhost/books?password_file=clerk.pw'
$ TESTS='postgres://clerk@localhost/books_test?password_file=clerk.pw'
```

`rights.sql` lets `clerk` read and add, and change two things: an account number, and the last number of a series. It may delete nothing and change no invoice. So "an invoice is never changed" does not rest on the program.

The commands below run in `examples/billing`.

## 2. Before anything runs

`sarfar check` reads the program. `sarfar db check` asks the database about each of its statements, and executes none:

```console
$ sarfar check main.sfr
main.sfr:8:1: @allow(db_write: "books") needs --allow-db-write books=URL
main.sfr:9:1: @allow(reveal) needs no grant: this file may show secret values with `reveal`
accounts.sfr:4:1: @allow(reveal) needs no grant: this file may show secret values with `reveal`
$ sarfar db check main.sfr --allow-db-read "books=$BOOKS"
database books: 23 statements, none executed: 23 fit
```

The tests of `rules.sfr` need no database. Those of `tests.sfr` call the entries on the one that is granted, and **what a test does there is rolled back when it ends** ([databases.md](databases.md), "Tests"): they can run again at once, in any order, and leave no row behind.

```console
$ sarfar test rules.sfr
running 4 tests
test the tax of a line is rounded half up, on the line ... ok
test an invoice says the sum of its lines ... ok
test credit notes for a whole line add up to it ... ok
test days late start on the day after the last one ... ok

test result: ok. 4 passed; 0 failed; 0 filtered out
$ sarfar test tests.sfr --allow-db-write "books=$TESTS"
running 14 tests
test the tax of a line is rounded half up, on the line ... ok
test an invoice says the sum of its lines ... ok
test credit notes for a whole line add up to it ... ok
test days late start on the day after the last one ... ok
test an invoice adds up and is due when the customer has to pay ... ok
test a request sent twice makes one invoice ... ok
test a refused invoice takes no number ... ok
test an invoice is paid in parts and never too much ... ok
test what is not paid is overdue from the day after ... ok
test no more is credited than was sold ... ok
test a small refund asks nobody, and none is more than is owed ... ok
test a large refund is paid after a yes ... ok
test and not after a no ... ok
test a month's report is the sum of its invoices and credit notes ... ok

test result: ok. 14 passed; 0 failed; 0 filtered out
```

The second database is there all the same. A test waits for the rows that somebody else is changing, and lets others wait; and it uses up numbers of a sequence, which PostgreSQL never takes back. (That is why the invoice numbers below do not come from one.)

One of them, in full:

```sfr
test "a refused invoice takes no number" {
    first := invoiced()
    refused := create_invoice("order-0002", first.head.customer_id, date(2026, 1, 11), [Order(sku: "DESC", quantity: 1)])
    assert_eq(refused, Result.Err(error: "there is no product DESC"))
    next := create_invoice("order-0003", first.head.customer_id, date(2026, 1, 11), [Order(sku: "BOOK", quantity: 1)]).expect("an invoice")
    assert_eq(first.head.number, "INV-2026-00001")
    assert_eq(next.head.number, "INV-2026-00002")
}
```

## 3. The service

```console
$ head -c 32 /dev/urandom > approval.key
$ sarfar serve main.sfr --listen 127.0.0.1:7370 --strict --allow-db-write "books=$BOOKS" --approvals asked --approval-key-file approval.key 2> serve.log &
$ until curl -s http://127.0.0.1:7370/health; do sleep 0.1; done
{"ok":true}
$ curl -s http://127.0.0.1:7370/entries | grep '"signature"'
      "signature": "add_customer(name: string, email: string, payment_days: int) -> Result[Customer, string]",
      "signature": "set_account(customer_id: int, iban: secret[string]) -> Result[string, string]",
      "signature": "add_product(product: Product) -> Result[Product, string]",
      "signature": "create_invoice(key: string, customer_id: int, issued: date, order: [Order]) -> Result[Invoice, string]",
      "signature": "account(number: string) -> Result[Account, string]",
      "signature": "record_payment(key: string, payment: Payment) -> Result[Balance, string]",
      "signature": "credit_invoice(key: string, number: string, issued: date, reason: string, items: [CreditItem]) -> Result[CreditNote, string]",
      "signature": "refund(key: string, number: string, paid_on: date, back: money[EUR]) -> Result[Balance, string]",
      "signature": "overdue(on: date) -> Result[[Overdue], string]",
      "signature": "monthly_report(month: date) -> Result[Report, string]",
```

Whoever starts it says which database `books` is, and holds the key for approvals. No request can change either. In use it needs a token, a proxy that speaks TLS, and a user of its own on the machine ([serving.md](serving.md), "Who may call").

A call is a `POST` of its arguments:

```console
$ call() { curl -s "http://127.0.0.1:7370/call/$1" -H 'Content-Type: application/json' -d "$2"; }
$ call add_customer '{"name": "Nordlicht GmbH", "email": "books@nordlicht.example", "payment_days": 14}'
{
  "ok": true,
  "status": "returned",
  "function": "add_customer",
  "result": {"Ok":{"value":{"id":1,"name":"Nordlicht GmbH","email":"books@nordlicht.example","payment_days":14}}},
  "stdout": "",
  "diagnostics": [],
  "capabilities": [
    {
      "kind": "db_write",
      "dir": null,
      "path": null,
      "name": "books",
      "file": "main.sfr",
      "span": {
        "start": {
          "line": 8,
          "column": 1
        },
        "end": {
          "line": 8,
          "column": 26
        }
      }
    },
    {
      "kind": "reveal",
      "dir": null,
      "path": null,
      "file": "main.sfr",
      "span": {
        "start": {
          "line": 9,
          "column": 1
        },
        "end": {
          "line": 9,
          "column": 15
        }
      }
    },
    {
      "kind": "reveal",
      "dir": null,
      "path": null,
      "file": "accounts.sfr",
      "span": {
        "start": {
          "line": 4,
          "column": 1
        },
        "end": {
          "line": 4,
          "column": 15
        }
      }
    }
  ]
}
```

From here on only the line with the result:

```console
$ result() { call "$1" "$2" | sed -n 's/^  "result": \(.*\),$/\1/p'; }
$ result set_account '{"customer_id": 1, "iban": "DE02120300000000202051"}'
{"Ok":{"value":"****2051"}}
$ result add_product '{"product": {"sku": "DESK", "name": "Desk", "price": {"amount": "249.00", "currency": "EUR"}, "tax_rate": "0.19"}}'
{"Ok":{"value":{"sku":"DESK","name":"Desk","price":{"amount":"249.00","currency":"EUR"},"tax_rate":"0.190"}}}
$ result add_product '{"product": {"sku": "BOOK", "name": "Book", "price": {"amount": "12.90", "currency": "EUR"}, "tax_rate": "0.07"}}'
{"Ok":{"value":{"sku":"BOOK","name":"Book","price":{"amount":"12.90","currency":"EUR"},"tax_rate":"0.070"}}}
```

The account number is declared `secret[string]`: no answer, message, or log of the service shows it, and a program that tried would not compile. It is in the database, where a refund finds it.

## 4. An invoice, sent twice

```console
$ ORDER='{"key": "order-0001", "customer_id": 1, "issued": "2026-01-10", "order": [{"sku": "DESK", "quantity": 4}, {"sku": "BOOK", "quantity": 3}]}'
$ result create_invoice "$ORDER" | tee first
{"Ok":{"value":{"head":{"number":"INV-2026-00001","customer_id":1,"issued":"2026-01-10","due":"2026-01-24"},"lines":[{"position":1,"sku":"DESK","description":"Desk","quantity":4,"price":{"amount":"249.00","currency":"EUR"},"tax_rate":"0.190","net":{"amount":"996.00","currency":"EUR"},"tax":{"amount":"189.24","currency":"EUR"}},{"position":2,"sku":"BOOK","description":"Book","quantity":3,"price":{"amount":"12.90","currency":"EUR"},"tax_rate":"0.070","net":{"amount":"38.70","currency":"EUR"},"tax":{"amount":"2.71","currency":"EUR"}}],"totals":{"net":{"amount":"1034.70","currency":"EUR"},"tax":{"amount":"191.95","currency":"EUR"},"gross":{"amount":"1226.65","currency":"EUR"}}}}}
$ result create_invoice "$ORDER" | cmp - first && echo "the same invoice"
the same invoice
$ result create_invoice '{"key": "order-0001", "customer_id": 1, "issued": "2026-01-10", "order": [{"sku": "DESK", "quantity": 1}]}'
{"Err":{"error":"the key order-0001 was used for another request"}}
```

`key` is the client's word for its request. When no answer comes, it sends the request again with the same key, and gets the invoice that was made, or has it made now. The note of the request and the invoice are one transaction (`once` in `requests.sfr`).

The same holds for the number. It is taken in the transaction of the invoice, so an invoice that is refused, or a server that dies in the middle, leaves no gap:

```console
$ result create_invoice '{"key": "order-0002", "customer_id": 1, "issued": "2026-01-11", "order": [{"sku": "DESC", "quantity": 1}]}'
{"Err":{"error":"there is no product DESC"}}
$ result create_invoice '{"key": "order-0003", "customer_id": 1, "issued": "2026-01-11", "order": [{"sku": "BOOK", "quantity": 1}]}' | grep -o 'INV-[0-9-]*'
INV-2026-00002
```

And for twenty clients at the same time, each with an order of its own. PostgreSQL refuses those that got in each other's way (`SQLSTATE 40001`), nothing of theirs was kept, and `db_retry` does them again:

```console
$ (for n in $(seq 20); do result create_invoice '{"key": "order-1'$n'00", "customer_id": 1, "issued": "2026-02-01", "order": [{"sku": "BOOK", "quantity": 1}]}' > made.$n & done; wait)
$ cat made.* | grep -o 'INV-[0-9-]*' | sort -u | sed -n '1p;$p;$='
INV-2026-00003
INV-2026-00022
20
```

What the types and the rules exclude never reaches the program:

```console
$ call create_invoice '{"key": "order-0004", "customer_id": 1, "issued": "2026-02-30", "order": []}' | grep '"message"'
      "message": "the arguments of `create_invoice` are refused: $.issued: expected a date string such as \"2026-12-15\" (YYYY-MM-DD, a day the calendar has), found the string \"2026-02-30\" (line 1, column 51)",
$ call record_payment '{"key": "payment-0", "payment": {"invoice": "INV-2026-00001", "received": "2026-01-20", "amount": {"amount": "10.005", "currency": "EUR"}, "reference": "x"}}' | grep '"message"'
      "message": "the arguments of `record_payment` are refused: $.payment.amount.amount: the amount 10.005 is finer than the minor unit of EUR, which has 2 decimal places: nothing is rounded (line 1, column 110)",
```

## 5. Payments, a credit note, and what is overdue

A payment may be a part. More than is open is refused:

```console
$ result record_payment '{"key": "payment-1", "payment": {"invoice": "INV-2026-00001", "received": "2026-01-20", "amount": {"amount": "1000.00", "currency": "EUR"}, "reference": "INV 1, part 1"}}'
{"Ok":{"value":{"gross":{"amount":"1226.65","currency":"EUR"},"credited":{"amount":"0.00","currency":"EUR"},"paid":{"amount":"1000.00","currency":"EUR"},"refunded":{"amount":"0.00","currency":"EUR"},"open":{"amount":"226.65","currency":"EUR"}}}}
$ result record_payment '{"key": "payment-2", "payment": {"invoice": "INV-2026-00001", "received": "2026-01-22", "amount": {"amount": "1000.00", "currency": "EUR"}, "reference": "INV 1"}}'
{"Err":{"error":"EUR 1000.00 is more than the EUR 226.65 that are open on INV-2026-00001"}}
$ result overdue '{"on": "2026-01-27"}'
{"Ok":{"value":[{"days_late":3,"invoice":{"number":"INV-2026-00001","customer":"Nordlicht GmbH","email":"books@nordlicht.example","due":"2026-01-24","open":{"amount":"226.65","currency":"EUR"}}},{"days_late":2,"invoice":{"number":"INV-2026-00002","customer":"Nordlicht GmbH","email":"books@nordlicht.example","due":"2026-01-25","open":{"amount":"13.80","currency":"EUR"}}}]}}
$ result record_payment '{"key": "payment-3", "payment": {"invoice": "INV-2026-00001", "received": "2026-01-28", "amount": {"amount": "226.65", "currency": "EUR"}, "reference": "INV 1, rest"}}'
{"Ok":{"value":{"gross":{"amount":"1226.65","currency":"EUR"},"credited":{"amount":"0.00","currency":"EUR"},"paid":{"amount":"1226.65","currency":"EUR"},"refunded":{"amount":"0.00","currency":"EUR"},"open":{"amount":"0.00","currency":"EUR"}}}}
```

Two payments at the same time cannot both take the last euro: the check and the row are one `SERIALIZABLE` transaction, and one of the two is done again and refused by the rule.

An invoice is never changed. What a customer sends back is a credit note beside it, and here more was paid than is owed after it, so `open` is below zero:

```console
$ result credit_invoice '{"key": "credit-01", "number": "INV-2026-00001", "issued": "2026-02-02", "reason": "two desks damaged", "items": [{"position": 1, "quantity": 2}]}'
{"Ok":{"value":{"number":"CN-2026-00001","invoice":"INV-2026-00001","issued":"2026-02-02","reason":"two desks damaged","totals":{"net":{"amount":"498.00","currency":"EUR"},"tax":{"amount":"94.62","currency":"EUR"},"gross":{"amount":"592.62","currency":"EUR"}},"balance":{"gross":{"amount":"1226.65","currency":"EUR"},"credited":{"amount":"592.62","currency":"EUR"},"paid":{"amount":"1226.65","currency":"EUR"},"refunded":{"amount":"0.00","currency":"EUR"},"open":{"amount":"-592.62","currency":"EUR"}}}}}
```

## 6. A refund that waits for a person

Up to EUR 500 the service pays back by itself. Above that it asks, and the call ends with 409 and the question:

```console
$ REFUND='{"key": "refund-01", "number": "INV-2026-00001", "paid_on": "2026-02-05", "back": {"amount": "592.62", "currency": "EUR"}}'
$ call refund "$REFUND" | grep -e '"status"' -e '"message"'
  "status": "needs_approval",
      "message": "stopped for the approval of a person: \"Pay EUR 592.62 back to Nordlicht GmbH, account ****2051, for INV-2026-00001?\": nobody has approved it yet",
$ result account '{"number": "INV-2026-00001"}' | grep -o '"refunded":{[^}]*}'
"refunded":{"amount":"0.00","currency":"EUR"}
```

Nothing was kept. A person who has the key reads the question on the server's machine and answers it; without `--yes` the command shows it and asks. Then the client makes the same call again:

```console
$ sarfar approve asked/*.request.json --key-file approval.key --by ann --yes | sed -n '/the question/,$p'
  the question:
    "Pay EUR 592.62 back to Nordlicht GmbH, account ****2051, for INV-2026-000
    01?"

  digest:
    a5513996093ad79d44c7e6c4b3eb87d7d95d10156218812681385e8d3aa97340
approved by "ann" until 2026-12-29T15:20:26.337Z, for one time: asked/a5513996093ad79d44c7e6c4b3eb87d7d95d10156218812681385e8d3aa97340.answer.json
$ result refund "$REFUND"
{"Ok":{"value":{"gross":{"amount":"1226.65","currency":"EUR"},"credited":{"amount":"592.62","currency":"EUR"},"paid":{"amount":"1226.65","currency":"EUR"},"refunded":{"amount":"592.62","currency":"EUR"},"open":{"amount":"0.00","currency":"EUR"}}}}
$ result refund "$REFUND" | grep -o '"open":{[^}]*}'
"open":{"amount":"0.00","currency":"EUR"}
```

The third call has the key of a request that was done, so it answers and pays nothing. The yes was for this program, these arguments, and one time.

## 7. The month

```console
$ result monthly_report '{"month": "2026-02-01"}'
{"Ok":{"value":{"month":"2026-02-01","invoices":20,"sales":[{"rate":"0.070","net":{"amount":"258.00","currency":"EUR"},"tax":{"amount":"18.00","currency":"EUR"}}],"credits":[{"rate":"0.190","net":{"amount":"498.00","currency":"EUR"},"tax":{"amount":"94.62","currency":"EUR"}}],"net":{"amount":"-240.00","currency":"EUR"},"tax":{"amount":"-76.62","currency":"EUR"},"received":{"amount":"0.00","currency":"EUR"},"refunded":{"amount":"592.62","currency":"EUR"}}}}
$ call monthly_report '{"month": "2026-02-02"}' | grep '"message"'
      "message": "the arguments of `monthly_report` do not meet `requires day(month) == 1` (line 341): month = 2026-02-02",
```

The report is checked against its own parts before it is given: `ensures result.net + net_of(&result.credits) == net_of(&result.sales)`, and the same for the tax.

## 8. An AI agent

The entries are tools of the [Model Context Protocol](https://modelcontextprotocol.io), at `/mcp` of the running service, or for an agent's host that starts its servers itself:

```json
{
  "mcpServers": {
    "billing": {"type": "http", "url": "http://127.0.0.1:7370/mcp"}
  }
}
```

`agent.py` (in `scripts/readme-files/`) talks to a service as such a host does:

```console
$ SERVE="main.sfr --strict --allow-db-write books=$BOOKS --approvals asked --approval-key-file approval.key"
$ python3 agent.py $SERVE -- tools/list | grep '"name": "[a-z_]*",$'
    "name": "add_customer",
    "name": "set_account",
    "name": "add_product",
    "name": "create_invoice",
    "name": "account",
    "name": "record_payment",
    "name": "credit_invoice",
    "name": "refund",
    "name": "overdue",
    "name": "monthly_report",
$ python3 agent.py $SERVE -- overdue '{"on": "2026-01-27"}' --first
{"ok":true,"status":"returned","function":"overdue","result":{"Ok":{"value":[{"days_late":2,"invoice":{"number":"INV-2026-00002","customer":"Nordlicht GmbH","email":"books@nordlicht.example","due":"2026-01-25","open":{"amount":"13.80","currency":"EUR"}}}]}},"stdout":"","diagnostics":[],"capabilities":[{"kind":"db_write","dir":null,"path":null,"name":"books","file":"main.sfr","span":{"start":{"line":8,"column":1},"end":{"line":8,"column":26}}},{"kind":"reveal","dir":null,"path":null,"file":"main.sfr","span":{"start":{"line":9,"column":1},"end":{"line":9,"column":15}}},{"kind":"reveal","dir":null,"path":null,"file":"accounts.sfr","span":{"start":{"line":4,"column":1},"end":{"line":4,"column":15}}}]}
```

What it reads of each tool before it calls one (v0.94) comes from three sides, and the description keeps them apart: the declaration and its rules, which are checked; what a call can do, which SARFAR found by following the code; and the `///` lines of the author, as a quote. Of the tool that pays money, and of one that only looks:

```console
$ tell() { python3 agent.py $SERVE -- tools/list | python3 -c 'import json, sys; [print(t["description"], t.get("annotations", "no annotations"), sep="\n") for t in json.load(sys.stdin) if t["name"] == sys.argv[1]]' $1; }
$ tell refund
`refund(key: string, number: string, paid_on: date, back: money[EUR]) -> Result[Balance, string]`

`requires back > nothing()`

What a call can do: writes the database `books`, asks a person.

Author's note, not checked by SARFAR:
> Pays back what a customer has too much on an invoice, to the account on
> file, and not more than that. Above EUR 500 a person has to say yes first:
> show them the question, and send the same request again when they have.
> `key` as for `create_invoice`.
no annotations
$ tell overdue
`overdue(on: date) -> Result[[Overdue], string]`

What a call can do: reads the database `books`.

Author's note, not checked by SARFAR:
> The invoices that are not paid in full and were due before `on`, the
> oldest first. There is no clock here: `on` is today, or the day you ask
> about.
{'readOnlyHint': True}
```

`refund` has no hint, so a host takes it for a tool that changes something, and most ask their user first. `overdue` has one, and the database holds it to that: its transactions are `READ ONLY`, though the service as a whole may write. The fields say what their names leave open:

```console
$ curl -s http://127.0.0.1:7370/openapi.json | python3 -c 'import json, sys; types = json.load(sys.stdin)["components"]["schemas"]; print(types["Product"]["properties"]["tax_rate"]["description"])'
an exact decimal, at most 18 places: a JSON number or a string of one, "19.99"

Author's note, not checked by SARFAR:
> A part of one: `0.19` is 19 percent.
```

The words behind `///` are for whoever calls, and say what the types cannot: that an invoice is final, that `key` makes it safe to send a request again, what to do when a person has to answer. Nobody checks them, so a rule that has to hold is not among them but in `requires`, in the table, or in the rights of `clerk`. Whoever approves the program reads the same words, beside what was found, with `sarfar check main.sfr --strict` ([audit.md](audit.md)).

Asked to pay back more than the limit, it is told whom to ask, and cannot answer itself:

```console
$ CREDIT='{"key": "credit-02", "number": "INV-2026-00001", "issued": "2026-02-10", "reason": "the others too", "items": [{"position": 1, "quantity": 2}]}'
$ python3 agent.py $SERVE -- credit_invoice "$CREDIT" --first | grep -o '"open":{[^}]*}'
"open":{"amount":"-592.62","currency":"EUR"}
$ python3 agent.py $SERVE -- refund '{"key": "refund-02", "number": "INV-2026-00001", "paid_on": "2026-02-11", "back": {"amount": "592.62", "currency": "EUR"}}' --first
stopped for the approval of a person: "Pay EUR 592.62 back to Nordlicht GmbH, account ****2051, for INV-2026-00001?": nobody has approved it yet

Only a person can answer this. You cannot approve it, and no tool can. Show the question to the person you work for, word for word, and wait. Once it is approved on the server's machine, make this call again with exactly the same arguments in the same order; until then it stops here each time.
```

## 9. Which rule is held by what

| Rule | Held by |
| --- | --- |
| Net and tax add up to the total | `invariant` of `Totals`, and a `check` of the table |
| The tax is rounded for each line, half up | `line` in `rules.sfr`, which names its `Rounding`; a test |
| Credit notes for all of a line add up to it, to the cent | `credited` takes the difference of two rounded amounts; `ensures`, a test |
| No more is paid than is open, credited than was sold, or paid back than is owed | A check in the transaction that writes, which is `SERIALIZABLE` |
| Numbers have no gaps, and none is given twice | `next_number` in that same transaction; the primary key |
| A request is done one time | `once`; the primary key of `requests` |
| An invoice is not changed or deleted | The rights of `clerk` |
| A large refund has a person's yes | `require_approval`, and who holds the key |
| No account number in an answer or a log | `secret[string]`; `@allow(reveal)` stands at the top of the files that can disclose, and `reveal(` in one of them |
| A statement fits the tables | `sarfar db check`, before it runs |

A rule about one row belongs into the table, where it holds for every program. A rule about several rows belongs into the program, where it has a name and a test, and it holds as long as every program that writes uses `SERIALIZABLE`, as SARFAR's do.

## 10. What it is not

It is an example, and leaves out what a real one needs: more than one currency, prices that change, delivery dates and the other fields a tax office wants on an invoice, users and who may do what, a file for the bank. `requests` grows with every call; old keys are yours to remove. The day is always the caller's word, since a program has no clock: a service that must not trust it asks the database, `select current_date`. When a step was approved and its transaction then met another one, the yes is used up and the person is asked again, because a yes is for one time.
