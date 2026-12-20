Diagnostics by kind (count of diagnostics; runs affected):
- E0029 cannot move a `string` out of a borrowed value: 58 diagnostics in 13 runs
    t04_cash_application r1 a1: cannot move a value of type `string` out of `parts` | mut y := part_to_int(parts[0])
    t06_split_purchases r1 a1: cannot move a value of type `string` out of `parts` | mm := parse_small(parts[1], 1, 12)
    t04_cash_application r2 a1: cannot move a value of type `string` out of `parts` | mut y := to_num(parts[0])
- E0028 use of moved value `_`: 36 diagnostics in 16 runs
    t01_invoice_vat r1 a1: use of moved value `currency` | net_m := money(round_to(net_sum, places), currency)
    t05_vat_treatment r1 a1: use of moved value `treatment` | treatment: treatment,
    t02_allocate r2 a1: use of moved value `parts` | for p in &parts {
- E0040 type `_` has no method or associated function `_`: 10 diagnostics in 5 runs
    t02_allocate r1 a1: type `[int]` has no method or associated function `push` | parts.push(b)
    t14_late_interest r3 a1: type `[LateCharge]` has no method or associated function `push` | lines.push(LateCharge(number: inv.number, days_late: 0, interest: money(0d, "EUR"), fee: money(0d, "EUR")))
    t20_depreciation r4 a1: type `[ScheduleYear]` has no method or associated function `push` | result.push(ScheduleYear(year: purchase_year, depreciation: cost, book_value: money(0.00d, cur)))
- E0034 cannot move `_` because it is borrowed, not owned: 6 diagnostics in 4 runs
    t15_cost_split r4 a1: cannot move `key` because it is borrowed, not owned | for i, s in key {
    t15_cost_split r5 a1: cannot move `key` because it is borrowed, not owned | for i, c in key {
    t15_cost_split r5 a2: cannot move `key` because it is borrowed, not owned | for i, c in key {
- E0005 expected `_`, a function, a struct, an enum, a `_`, an `_` block, a `_`, a `_`, or `_`: 4 diagnostics in 1 runs
    t01_invoice_vat r4 a2: expected `main`, a function, a struct, an enum, a `trait`, an `impl` block, a `test`, a `const`, or `@allow` | if *currency == "KWD" {
- E0005 expected `_` and a return type: 3 diagnostics in 3 runs
    t02_allocate r4 a1: expected `->` and a return type | shares_push(xs: &mut [int], v: int) {
    t18_journal_posting r2 a1: expected `->` and a return type | add_net(net: &mut Map[int, decimal], acct: int, v: decimal) {
    t18_journal_posting r5 a1: expected `->` and a return type | add_net(net: &mut Map[int, decimal], acct: int, delta: decimal) {
- E0005 expected a type (`_`, `_`, `_`, `_`, `_`, `_`, `_`, `_`, `_`, or a struct or enum name): 3 diagnostics in 3 runs
    t02_allocate r4 a1: expected a type (`int`, `float`, `decimal`, `string`, `bool`, `[...]`, `&...`, `fn(...) -> ...`, `dyn Trait`, or a struct or enum name) | shares_push(xs: &mut [int], v: int) {
    t18_journal_posting r2 a1: expected a type (`int`, `float`, `decimal`, `string`, `bool`, `[...]`, `&...`, `fn(...) -> ...`, `dyn Trait`, or a struct or enum name) | add_net(net: &mut Map[int, decimal], acct: int, v: decimal) {
    t18_journal_posting r5 a1: expected a type (`int`, `float`, `decimal`, `string`, `bool`, `[...]`, `&...`, `fn(...) -> ...`, `dyn Trait`, or a struct or enum name) | add_net(net: &mut Map[int, decimal], acct: int, delta: decimal) {
- E0039 unknown type `_`: 2 diagnostics in 1 runs
    t06_split_purchases r3 a1: unknown type `Request` | approvals(requests: [Request], rates: Map[string, decimal]) -> Result[[[string]], string] {
- E0006 undefined name `_`: 2 diagnostics in 1 runs
    t06_split_purchases r3 a1: undefined name `Request` | (test program)
- E0005 expected an expression, found `_`: 1 diagnostics in 1 runs
    t01_invoice_vat r4 a2: expected an expression, found `*` | if *currency == "JPY" {
- E0005 expected `_` to start a block: 1 diagnostics in 1 runs
    t01_invoice_vat r4 a2: expected `{` to start a block | if *currency == "JPY" {
- E0005 expected a newline between statements: 1 diagnostics in 1 runs
    t01_invoice_vat r4 a2: expected a newline between statements | if *currency == "JPY" {
- E0029 cannot move a `InvoiceLine` out of a borrowed value: 1 diagnostics in 1 runs
    t07_credit_note r1 a1: cannot move a value of type `InvoiceLine` out of `invoice_lines` | line := invoice_lines[i]
- E0012 cannot assign to `_` because it is not mutable: 1 diagnostics in 1 runs
    t17_three_way_match r5 a1: cannot assign to `rest` because it is not mutable | rest = 0

First attempts that did not compile, by the set of ids:
- E0028: 14
- E0029: 12
- E0040: 5
- E0005: 3
- E0034: 3
- E0006, E0039: 1
- E0029, E0034: 1
- E0012: 1
