# t06 rules (never shown to the model)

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
