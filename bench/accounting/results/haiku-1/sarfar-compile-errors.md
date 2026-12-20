Diagnostics by kind (count of diagnostics; runs affected):
- E0028 use of moved value `_`: 66 diagnostics in 19 runs
    t01_invoice_vat r1 a1: use of moved value `currency` | line_net := money(round_to(raw, places), currency)
    t01_invoice_vat r1 a2: use of moved value `currency` | line_net := money(round_to(raw, places), clone(currency))
    t05_vat_treatment r1 a1: use of moved value `treatment` | treatment: treatment,
- E0029 cannot move a `string` out of a borrowed value: 31 diagnostics in 10 runs
    t04_cash_application r1 a1: cannot move a value of type `string` out of `a` | da := day_number(a.date)
    t09_instalments r1 a1: cannot move a value of type `string` out of `parts` | y := parse_part(parts[0])?
    t09_instalments r2 a1: cannot move a value of type `string` out of `parts` | y := parse_int(parts[0])?
- E0006 undefined name `_`: 22 diagnostics in 6 runs
    t08_marketplace_payout r1 a1: undefined name `SellerLine` | push(&mut lines, SellerLine(
    t19_gross_checkout r1 a1: undefined name `CheckoutResult` | return CheckoutResult(
    t08_marketplace_payout r2 a1: undefined name `SellerLine` | push(&mut lines, SellerLine(
- E0039 unknown type `_`: 21 diagnostics in 6 runs
    t08_marketplace_payout r1 a1: unknown type `Item` | settle_order(items: [Item], voucher: money) -> Settlement {
    t19_gross_checkout r1 a1: unknown type `CartItem` | checkout(items: [CartItem], coupon_pct: decimal, voucher: money, shipping_fee: money, gift_card: money) -> CheckoutResul
    t08_marketplace_payout r2 a1: unknown type `Item` | settle_order(items: [Item], voucher: money) -> Settlement {
- E0035 `_` is lent as `_` and used again in the same call: 5 diagnostics in 2 runs
    t18_journal_posting r3 a1: `bal` is lent as `&mut bal` and used again in the same call | bal.insert(line.account, bal.get(line.account).unwrap_or(0d) + eur)
    t18_journal_posting r4 a1: `net` is lent as `&mut net` and used again in the same call | net.insert(l.account, net.get(l.account).unwrap_or(0d) + signed)
- E0008 type mismatch: expected `_`, found `_`: 3 diagnostics in 3 runs
    t06_split_purchases r3 a1: type mismatch: expected `&Request`, found `Request` | e := eur_amount(r, &rates)?
    t01_invoice_vat r4 a1: type mismatch: expected `&Line`, found `Line` | ln := line_net(line, places)
    t14_late_interest r4 a1: type mismatch: expected `&Invoice`, found `Invoice` | line := charge_for(inv, rate_pct)
- E0030 cannot move `_` inside a loop; it was declared outside the loop: 3 diagnostics in 3 runs
    t02_allocate r5 a1: cannot move `cur` inside a loop; it was declared outside the loop | m := cents_to_money(c, cur)?
    t04_cash_application r5 a2: cannot move `payment_date` inside a loop; it was declared outside the loop | if inv.discount_pct > 0d && days_of(payment_date) - days_of(inv.date) <= inv.discount_days {
    t09_instalments r5 a1: cannot move `start` inside a loop; it was declared outside the loop | push(&mut payments, Payment(due_date: instalment_date(start, k), amount: cents_money(c)?))
- E0034 cannot move `_` because it is borrowed, not owned: 2 diagnostics in 1 runs
    t12_usage_billing r2 a1: cannot move `tiers` because it is borrowed, not owned | for t in tiers {
- E0005 expected `_` and a return type: 1 diagnostics in 1 runs
    t18_journal_posting r2 a1: expected `->` and a return type | add_to(net: &mut Map[int, decimal], account: int, delta: decimal) {
- E0005 expected a type (`_`, `_`, `_`, `_`, `_`, `_`, `_`, `_`, `_`, or a struct or enum name): 1 diagnostics in 1 runs
    t18_journal_posting r2 a1: expected a type (`int`, `float`, `decimal`, `string`, `bool`, `[...]`, `&...`, `fn(...) -> ...`, `dyn Trait`, or a struct or enum name) | add_to(net: &mut Map[int, decimal], account: int, delta: decimal) {
- E0029 cannot move a `PoLine` out of a borrowed value: 1 diagnostics in 1 runs
    t17_three_way_match r3 a1: cannot move a value of type `PoLine` out of `po_lines` | po := po_lines[idx]
- E0005 expected `_` in a binding: 1 diagnostics in 1 runs
    t07_credit_note r4 a1: expected `:=` in a binding | mut credits: [money] = []
- E0005 expected an expression, found `_`: 1 diagnostics in 1 runs
    t07_credit_note r4 a1: expected an expression, found `=` | mut credits: [money] = []
- E0005 expected an expression: 1 diagnostics in 1 runs
    t07_credit_note r4 a1: expected an expression | mut credits: [money] = []
- E0017 unreachable statement: 1 diagnostics in 1 runs
    t04_cash_application r5 a1: unreachable statement | return 0

First attempts that did not compile, by the set of ids:
- E0028: 12
- E0006, E0039: 6
- E0029: 4
- E0028, E0029: 4
- E0008: 3
- E0005: 2
- E0035: 2
- E0034: 1
- E0030: 1
- E0017: 1
- E0029, E0030: 1
