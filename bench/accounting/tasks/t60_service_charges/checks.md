# t60_service_charges: the rules on both sides (never shown to the model)

One row for each rule, in the order in which both sides check them. `parity.py` reads this table, compares it with
`sig.sfr` and `sig.py`, and runs every pair on good and bad values. The Python side raises when the condition holds.

| Rule | Declared on | SARFAR | Python: where, condition, message |
|---|---|---|---|
| C1 | Cost | `invariant sign(amount) >= 0` | `Cost.__post_init__`: `not self.amount >= 0`, "a cost must not be negative" |
| C2 | Flat | `invariant area > 0d` | `Flat.__post_init__`: `not self.area > 0`, "an area must be above zero" |
| C3 | Tenancy | `invariant moved_in <= moved_out` | `Tenancy.__post_init__`: `not self.moved_in <= self.moved_out`, "a tenancy must not end before it starts" |
| C4 | Tenancy | `invariant persons >= 1` | `Tenancy.__post_init__`: `not self.persons >= 1`, "a tenancy needs at least one person" |
| C5 | Tenancy | `invariant sign(advances) >= 0` | `Tenancy.__post_init__`: `not self.advances >= 0`, "the advances must not be negative" |
| C6 | Cap | `invariant sign(yearly) >= 0` | `Cap.__post_init__`: `not self.yearly >= 0`, "a cap must not be negative" |
| C7 | the request / the result | `requires year >= 2000 && year <= 2100` | `check_request`: `not 2000 <= r.year <= 2100`, "the year must be from 2000 to 2100" |
| C8 | the request / the result | `requires len(flats) >= 1 && len(costs) >= 1 && len(tenancies) >= 1` | `check_request`: `not (len(r.flats) >= 1 and len(r.costs) >= 1 and len(r.tenancies) >= 1)`, "there must be a flat, a cost and a tenancy" |
| C9 | the request / the result | `requires distinct(map(&flats, fn(f) { f.flat }))` | `check_request`: `not distinct([f.flat for f in r.flats])`, "a flat is given twice" |
| C10 | the request / the result | `requires distinct(map(&tenancies, fn(t) { t.number }))` | `check_request`: `not distinct([t.number for t in r.tenancies])`, "a tenancy is given twice" |
| C11 | the request / the result | `requires distinct(map(&caps, fn(c) { c.tenancy }))` | `check_request`: `not distinct([c.tenancy for c in r.caps])`, "a tenancy has two caps" |
| C12 | the request / the result | `requires all_known(map(&tenancies, fn(t) { t.flat }), map(&flats, fn(f) { f.flat }))` | `check_request`: `not all_known([t.flat for t in r.tenancies], [f.flat for f in r.flats])`, "a tenancy of an unknown flat" |
| C13 | the request / the result | `requires all_known(map(&caps, fn(c) { c.tenancy }), map(&tenancies, fn(t) { t.number }))` | `check_request`: `not all_known([c.tenancy for c in r.caps], [t.number for t in r.tenancies])`, "a cap of an unknown tenancy" |
| C14 | the request / the result | `requires all(&tenancies, fn(t) { t.moved_in <= date(year, 12, 31) && t.moved_out >= date(year, 1, 1) })` | `check_request`: `not all(t.moved_in <= date(r.year, 12, 31) and t.moved_out >= date(r.year, 1, 1) for t in r.tenancies)`, "a tenancy has no day in the year" |
| C15 | the request / the result | `requires no_overlap(&tenancies)` | `check_request`: `not no_overlap(r.tenancies)`, "a flat has two tenancies on the same day" |
| C16 | the request / the result | `ensures map(&result.statements, fn(s) { s.tenancy }) == map(&tenancies, fn(t) { t.number })` | `check_result`: `not [s.tenancy for s in statements] == [t.number for t in request.tenancies]`, "there must be one statement for each tenancy, in order" |
| C17 | the request / the result | `ensures map(&result.statements, fn(s) { s.advances }) == map(&tenancies, fn(t) { t.advances })` | `check_result`: `not [s.advances for s in statements] == [t.advances for t in request.tenancies]`, "the advances must be those of the request" |
| C18 | the request / the result | `ensures all(&result.statements, fn(s) { s.days >= 1 && s.days <= days_of_year(year) })` | `check_result`: `not all(1 <= s.days <= days_of_year(request.year) for s in statements)`, "the days must be days of the year" |
| C19 | the request / the result | `ensures shares_complete(&result.statements, len(costs))` | `check_result`: `not shares_complete(statements, len(request.costs))`, "a statement must have one share for each cost" |
| C20 | the request / the result | `ensures all(&result.statements, fn(s) { all(&s.shares, fn(share) { sign(share) >= 0 }) && sign(s.over_cap) >= 0 })` | `check_result`: `not all(all(share >= 0 for share in s.shares) and s.over_cap >= 0 for s in statements)`, "no share and nothing over the cap may be negative" |
| C21 | the request / the result | `ensures within_caps(&result.statements, &costs, &caps)` | `check_result`: `not within_caps(statements, request.costs, request.caps)`, "no tenant may pay more than the cap" |
| C22 | the request / the result | `ensures all(&result.statements, fn(s) { s.charged == sum(s.shares) - s.over_cap })` | `check_result`: `not all(s.charged == sum(s.shares) - s.over_cap for s in statements)`, "the amount charged must be the shares less what is over the cap" |
| C23 | the request / the result | `ensures all(&result.statements, fn(s) { s.balance == s.charged - s.advances })` | `check_result`: `not all(s.balance == s.charged - s.advances for s in statements)`, "the balance must be the amount charged less the advances" |
| C24 | the request / the result | `ensures result.total_costs == sum(map(&costs, fn(c) { c.amount }))` | `check_result`: `not result.total_costs == sum(c.amount for c in request.costs)`, "the total must be the sum of the costs" |
| C25 | the request / the result | `ensures sum(map(&result.statements, fn(s) { s.charged })) + result.owner_share == result.total_costs` | `check_result`: `not sum(s.charged for s in statements) + result.owner_share == result.total_costs`, "tenants and owner must bear the costs exactly" |
