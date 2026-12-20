# Contracts: rules a reviewer writes, checked on every run

SARFAR v0.74 lets the person who reviews a function write its rules into the declaration. The body under the declaration can then be written by anyone, an AI agent included: when it breaks a rule, the program stops at that point with `SFR-E0105`, and the wrong amount is never returned, stored, or printed.

Contracts are run-time checks. Nothing is proved before the program runs: a rule is tested on the values of each call, each `return`, and each value built, and it stops the program when those values break it.

This page is for the reviewer. It says what a rule can state, how to choose rules for accounting code, and what a contract does not do. The syntax is in `grammar.md` ("Contracts"), the diagnostics are `SFR-E0105` and `SFR-E0106` in `diagnostics.md`, and `examples/contracts.sfr` runs everything below.

## The three kinds of rule

```sfr
split_bill(total: money, people: int) -> [money]
    requires people > 0
    requires sign(total) >= 0
    ensures len(result) == people
    ensures sum(result) == total
{
    return split(total, people, Leftover.Spread)
}
```

| Clause | Where | Checked | It may name |
| --- | --- | --- | --- |
| `requires cond` | between a function's return type and its body | at every call, before the body runs | the parameters |
| `ensures cond` | the same place | at every `return`, before the caller gets the value; for a function without `-> type` (v0.72), wherever it ends | the parameters, and `result`, the returned value (none in a function without a result) |
| `invariant cond` | after a struct's fields | whenever a value of the struct is built, and after every assignment to one of its fields | the struct's fields |

A broken `requires` is the caller's mistake, and the diagnostic points at the call. A broken `ensures` is the body's mistake, and it points at the `return`. A broken `invariant` points at the literal or the assignment. Each message quotes the rule, says which line declares it, and prints the value of every name in it:

```text
error[SFR-E0105]: contract broken: `split_bill` returned a value that does not meet `ensures sum(result) == total` (line 6): result = [EUR 33.33, EUR 33.33, EUR 33.33], total = EUR 100.00
  --> examples/errors/broken-contract.sfr:13:5
   |
13 |     return parts
   |     ^^^^^^^^^^^^
   |
   = suggested fix: Change the body of `split_bill` so that `sum(result) == total` holds for the value returned here. The rule is part of the declaration: do not change it to make the body pass.
   = docs: docs/diagnostics.md#sfr-e0105
```

That is what `sarfar run examples/errors/broken-contract.sfr` reports, after the line the program printed before it: three parts of 33.33 for a bill of 100.00.

## What you can rely on

- **Contracts are always checked.** No flag, build mode, environment variable, or declaration turns them off, in `sarfar run`, in `sarfar test`, or under `sarfar mcp`. This is on purpose. A check that a deployment can switch off protects the test run and not the payment run.
- **A broken rule cannot be handled away.** `SFR-E0105` is not a value. No `match`, `?`, or `unwrap_or` catches it; the program stops, and what it printed before is kept.
- **A rule cannot change the result.** A clause only reads. The checker refuses, before anything runs, a clause that assigns, lends as `&mut`, moves a value away, prints or reads a file (itself or through a function it calls), uses a function value it was handed, or reaches a function that calls a function value kept in data (`SFR-E0106`). So adding a rule to a correct program never changes what the program computes or prints; it can only stop a wrong one.
- **The words in a rule mean what the language says.** `sum`, `sign`, `len`, `abs`, `all`, `map`, and every other built-in or prelude function, and the methods the prelude gives `Option` and `Result` (`is_some`, `unwrap_or`, ...), cannot be declared again by any file of the program (`SFR-E0007`). A rule in a library imported with an alias never takes a name from the program that imports it (`SFR-E0006`).
- **The body cannot change what the rule reads.** A clause sees the parameters as the caller passed them, even if the body moves or shadows them, and `result` is the value that is really returned. The one exception is a `&mut` parameter, which an `ensures` sees as the function leaves it, because that is what the caller gets back.
- **A struct with an invariant holds it whenever it exists.** Every way to make or change a value is checked: a literal, a `..base` update, and an assignment to a field or to anything inside one, also through a `&mut` borrow. The one way that could not be checked, a `&mut` loan of a field (`push(&mut entry.lines, x)`), does not compile for such a struct.
- **A trait's rules bind every implementation.** Clauses on a trait method are checked for every `impl`, called directly, through a generic function, or through `dyn`. An `impl` can add promises (`ensures`), not demands (`requires`).

## What a reviewer must read besides the clause

A clause is as trustworthy as everything it calls. The language fixes the meaning of its own words; the rest is code, and whoever may change that code may change what the rule checks. Read, and protect in review the same way as the clause itself:

- **The declared functions a clause calls**, and the functions those call. `ensures balanced(&result)` is only the rule that `balanced` implements; a body's author who may also edit `balanced` can make it return `true`. Hover on a call in an editor, or `sarfar_symbols`, shows where each one is declared. Prefer built-ins in a clause (`sum(...) == total`) to a helper where one will do.
- **The methods a clause calls on program types.** `self.balance()` in a clause is the method of that type, written by whoever wrote the type. Methods of `Option` and `Result` from the prelude are fixed.
- **Every `impl` of a trait method a clause calls.** A clause in a trait, or in a generic function, that calls `self.amount()` runs the `amount` of whatever type implements the trait, a type added later included. The trait's own clauses bind every `impl`; what an `impl`'s methods return is the `impl`'s.
- **The constants a clause uses.** `percent <= LIMIT` is a rule about `LIMIT` too.
- **The struct a rule is about.** An invariant protects the fields it names, in the struct that declares it. A function that returns another struct, or the same data in a tuple, is not covered by it.
- **That the clause is still there.** Nothing in the language stops an edit that deletes or weakens a clause; a contract is checked, not locked. `sarfar_symbols` lists every declaration's `contracts`, which makes a diff of the rules cheap to review.

What a reviewer does not need to read to trust a clause: the body of the function it is on, any code that only calls that function, closures and function values in the program's data (a clause cannot reach one), and, for a library imported with an alias, the program that imports it.

## Three rules of accounting

### 1. Parts add up

Whenever one amount becomes several (a payment split by weights, an invoice across cost centres, instalments, revenue over months), the parts must add up to the amount, to the cent. This is the rule AI-written code breaks most often: each part is rounded, and the cent that rounding loses or gains is never put anywhere.

```sfr
split_bill(total: money, people: int) -> [money]
    requires people > 0
    requires sign(total) >= 0
    ensures len(result) == people
    ensures sum(result) == total
```

`sum(xs)` adds an `[int]`, a `[decimal]`, or a `[money]`, and stops on mixed currencies, so the rule checks the currency too. For an array of structs, add up one field with a closure: `sum(map(&result, fn(p) { p.amount })) == total`. When the list may be empty, give the sum its zero, since no money has no currency: `sum(parts, money(0d, "EUR"))`. The second argument is any starting value, which also states rules such as "the costs and the recoverable VAT add up to the gross": `sum(map(&result.bookings, fn(b) { b.cost }), result.recoverable_vat) == net + vat`.

### 2. A journal entry balances

State the rule on the data, not on each function that posts. Then no function, old or new, can build an entry that does not balance.

```sfr
struct Line {
    account: string,
    debit: money,
    credit: money
    invariant sign(debit) >= 0 && sign(credit) >= 0
    invariant sign(debit) == 0 || sign(credit) == 0
}

struct Entry {
    memo: string,
    lines: [Line]
    invariant len(lines) >= 2
    invariant sum(map(&lines, fn(l) { l.debit })) == sum(map(&lines, fn(l) { l.credit }))
}
```

The invariants are checked in order, so the second one of `Entry` only runs on an entry that has lines. An assignment to a field is checked at once. To change two fields that only hold together, build the new value in one step: `entry = Entry(lines: new_lines, ..entry)`.

### 3. A schedule ends at zero

A loan schedule, a depreciation plan, and a release of deferred revenue all walk a balance down. The rules are about the end and about the whole: the last balance is zero, and what was paid adds up to what was owed.

```sfr
pay_down(loan: money, monthly: money) -> [Month]
    requires sign(loan) > 0 && sign(monthly) > 0
    ensures len(result) > 0
    ensures sign(result[len(result) - 1].balance) == 0
    ensures sum(map(&result, fn(m) { m.paid })) == loan
```

The first `ensures` makes the index in the second one safe: clauses run in the order written, and the first one that fails stops the program. If a clause itself fails, for example by indexing an empty array, that error is reported, and its message ends with the clause it happened in.

## Two worked examples, with dates and with `prorate`

Both were run with `sarfar` 0.74.0; the output is copied from the terminal.

### Due dates a month apart

A month is not 30 days. With `date` values (v0.73) the rule says so directly: the last due date is `count - 1` months after the first, under the same `MonthEnd` rule the body must use.

```sfr
// Monthly due dates: the last one is `count - 1` months after the first,
// on the same day or, in a shorter month, on its last day.
due_dates(first: date, count: int) -> [date]
    requires count > 0
    ensures len(result) == count
    ensures result[0] == first
    ensures result[len(result) - 1] == first.add_months(count - 1, MonthEnd.Clamp)
{
    mut dates: [date] := []
    for n in 0..count {
        dates.push(first.add_months(n, MonthEnd.Clamp))
    }
    return dates
}

main {
    echo(due_dates(date(2026, 1, 31), 3))
}
```

```text
$ sarfar run due_dates.sfr
[2026-01-31, 2026-02-28, 2026-03-31]
```

`due_dates_broken.sfr` is the same file with one change, the plausible mistake of adding 30 days a month: `first.add_days(30 * n)` in place of `first.add_months(n, MonthEnd.Clamp)`. It compiles, and without the third `ensures` it would print `[2026-01-31, 2026-03-02, 2026-04-01]`. With it:

```text
$ sarfar run due_dates_broken.sfr
error[SFR-E0105]: contract broken: `due_dates` returned a value that does not meet `ensures result[len(result) - 1] == first.add_months(count - 1, MonthEnd.Clamp)` (line 7): result = [2026-01-31, 2026-03-02, 2026-04-01], first = 2026-01-31, count = 3
  --> due_dates_broken.sfr:13:5
   |
13 |     return dates
   |     ^^^^^^^^^^^^
   |
   = suggested fix: Change the body of `due_dates` so that `result[len(result) - 1] == first.add_months(count - 1, MonthEnd.Clamp)` holds for the value returned here. The rule is part of the declaration: do not change it to make the body pass.
   = docs: docs/diagnostics.md#sfr-e0105
```

The dates in the message are printed as `YYYY-MM-DD`, as `echo` prints them.

### A share is prorated and rounded once

`prorate(m, part, whole, r)` (v0.70) multiplies before it divides and rounds once, so each part is as exact as one rounding allows; v0.71 refuses the `amount * w / total` that would round twice (`SFR-E0099`). The parts must still add up to the amount, which no rounding of each part guarantees: the last part takes what is left, and the rule says so.

```sfr
// An amount shared out by weights: each part but the last is prorated
// and rounded once, and the last takes what is left.
share_out(amount: money, weights: [int]) -> [money]
    requires len(weights) > 0
    requires all(&weights, fn(w) { w > 0 })
    ensures len(result) == len(weights)
    ensures result.sum() == amount
{
    total := weights.sum()
    mut parts: [money] := []
    mut given := money(0d, currency(amount))
    for i in 0..len(weights) - 1 {
        part := prorate(amount, weights[i], total, Rounding.HalfUp)
        parts.push(part)
        given = given + part
    }
    parts.push(amount - given)
    return parts
}

main {
    echo(share_out(money(100d, "EUR"), [1, 1, 1]))
}
```

```text
$ sarfar run share_out.sfr
[EUR 33.33, EUR 33.33, EUR 33.34]
```

`share_out_broken.sfr` prorates every part, the last one included (`for w in &weights { parts.push(prorate(amount, w, total, Rounding.HalfUp)) }`):

```text
$ sarfar run share_out_broken.sfr
error[SFR-E0105]: contract broken: `share_out` returned a value that does not meet `ensures result.sum() == amount` (line 7): result = [EUR 33.33, EUR 33.33, EUR 33.33], amount = EUR 100.00
  --> share_out_broken.sfr:14:5
   |
14 |     return parts
   |     ^^^^^^^^^^^^
   |
   = suggested fix: Change the body of `share_out` so that `result.sum() == amount` holds for the value returned here. The rule is part of the declaration: do not change it to make the body pass.
   = docs: docs/diagnostics.md#sfr-e0105
```

`result.sum()` is the built-in `sum(result)` written as a method (v0.72); a program cannot declare a `sum` of its own (`SFR-E0007`), so the rule means the built-in.

## Rules and data from outside (v0.77)

A struct's invariant also holds for every value `from_json` decodes into the struct (`json.md`): the clauses run on each decoded struct, the innermost first, before the program sees the value. So a rule written once in the declaration covers the literals the program writes and the documents it is handed, and a reviewer does not have to look for a second check after each decode.

```sfr
struct Line {
    account: string,
    debit: money[EUR],
    credit: money[EUR]
    invariant sign(debit) >= 0 && sign(credit) >= 0
    invariant sign(debit) == 0 || sign(credit) == 0
}

main {
    lines: Result[[Line], string] := from_json(read_file("lines.json")?)
    match lines {
        Ok(value) { echo(len(value)) }
        Err(error) { echo(error) }      (* $[3]: this `Line` does not meet `invariant sign(debit) == 0 || sign(credit) == 0` *)
    }
}
```

A decoded value that breaks its rule is the `Err` of the decode, not the stop of `SFR-E0105`. The stop is for a program that built a wrong value itself; here the program was handed wrong data, which it must be able to refuse and report, and the value does not exist either way. `Line.from_json(text)?` in `main`, or `.expect(...)`, stops the program for whoever wants that.

## Rules of a function a host calls (v0.78)

An `@entry` function (`calling.md`) is called by a host with JSON arguments, and its contract is the contract with that host. Its `requires` clauses are checked on the decoded arguments before its body runs, as for any call; one that does not hold is reported as the caller's fault, `SFR-E0122` with category `call` and exit code 5 for `sarfar call`, in words a host can show: the rule, its line, and the value of each parameter it reads (`<secret>` for a secret). Its `ensures` clauses are checked on the result, and one that does not hold is the program's fault, `SFR-E0105`, as everywhere: the result is never written. A `requires` of a function the entry calls is the program's too, `SFR-E0105`: the entry called it wrongly. `sarfar call FILE --list` and the `sarfar_entries` tool list every entry's clauses as text, so an integration can show a user the rules before it calls.

## How to choose rules

- **Write what the ticket says in one line.** "The months must add up exactly to the invoice", "the instalment is never more than a regular one", "the refund is never negative". If the sentence is in the ticket, it belongs in the declaration.
- **Prefer a total to a formula.** `sum(result) == total` is true of every correct split, whatever the rounding rule. A rule that repeats the body's calculation is as likely to be wrong as the body.
- **State size and sign.** `len(result) == len(weights)`, `sign(result) >= 0`, `result <= amount`. They are cheap, and they catch a dropped or doubled line and a sign error.
- **Put data rules on the struct.** A line that is debit or credit, a percentage between 0 and 100, a balance that is not negative. One invariant covers every function that touches the type.
- **Reject bad input with `requires`, or with `Result`.** Use `requires` for what a caller must never do (a count of zero, a negative principal): breaking it stops the program. Use `Result.Err` for what the business expects to happen (a key that does not add up to 100, a plan the customer cannot have): that is an answer, not a bug.
- **Read the rules before the body.** In an editor, hover over a call shows the function's clauses. Under `sarfar mcp`, `sarfar_symbols` lists each declaration's `contracts`, so an agent sees the rules of the function it is asked to write.

## What it costs

- Each clause runs on every call or `return`, like any other code, and counts in a step limit. `sum` and `map` walk the list once.
- An `ensures` that names a parameter passed by value needs that value on return, after the body may have moved it. The interpreter copies each such parameter on entry: a deep copy for an array, a map, or a struct, as large as the value, once per call. A parameter of a copied type (`int`, `money`, `string`) costs nothing to speak of, and a `&T` parameter is not copied at all, so take large values by `&T` in functions whose `ensures` reads them.
- An invariant runs once for each value built and once for each assignment into it.

## What a contract does not do

- It does not prove anything before the program runs. A rule is checked on the values that actually arrive, so a mistake that no run has met yet is still there. Tests still matter: they are what makes a broken rule show up before production does.
- It does not check the code a clause calls. See "What a reviewer must read besides the clause".
- It cannot name the value of a `&mut` parameter on entry, or the value of an expression on entry (`old(...)`); only the parameters themselves.
- There are no loop invariants, and no clauses on closures, on `main`, or on `test` blocks.
- A clause cannot call a helper that itself calls a function value out of a local, a field, or a list, even a harmless one (`SFR-E0106`): a function reached from a clause may call only the function values that are its own parameters.
- Renaming a parameter of a trait method that has clauses is refused by the editor's rename: the `impl`s must use the same name, and they are renamed by hand.

## Evidence: five benchmark programs

`examples/contracts/` holds five programs that an AI model wrote for the accounting benchmark with SARFAR 0.70 (tasks t02, t09, t15, t22, and t26; the files name their source under `bench/accounting/results/`). In t09 the model's own `days_in_month(y, m)` is renamed `days_in_month_of`, since `days_in_month` is a built-in since v0.73 and a program cannot declare a function of that name. Each has the contract a reviewer would write on the declaration the task requires, and prints the task's examples. Next to each is a copy with one plausible mistake in the body:

| Program | The mistake | Without the contract | With it |
| --- | --- | --- | --- |
| `t02_allocate_broken.sfr` | the left-over cents are dropped | 33.33 three times for 100.00 | `SFR-E0105`, `ensures sum(result, money(0d, "EUR")) == total` |
| `t09_instalments_broken.sfr` | every instalment is rounded, none takes the difference | 999.99 scheduled for an invoice of 1,000.00 | `SFR-E0105`, the instalments add up to the total |
| `t15_cost_split_broken.sfr` | the rounding difference is not put on the largest cost centre | an invoice booked one cent short | `SFR-E0105`, costs plus recoverable VAT are the gross |
| `t22_deferred_revenue_broken.sfr` | the last month gets its own rounded share | 1,199.99 released of 1,200.00 | `SFR-E0105`, the months and the refund add up to the invoice |
| `t26_loan_schedule_broken.sfr` | the last month is not treated apart | a schedule that ends with 1,494.03 still owed | `SFR-E0105`, the last balance is zero |

The tests run all ten, and run each broken copy again with its clauses taken out, to show that it then returns the wrong figures without any error (`a_one_line_rule_stops_five_plausible_mistakes_in_benchmark_programs` in `crates/sarfarc/tests/contracts.rs`).
