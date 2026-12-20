# Ticket IC-31: Approval routing for purchase requests — stop split purchases

**From:** Internal Control

Policy PR-4 says every purchase request needs approval from the requester's manager. Requests over €1,000 also need Finance, and requests over €10,000 also need the CFO.

We have found people splitting one purchase into several small requests to stay under these limits. From now on, to decide which approvals a request needs, add it to the earlier requests by the same person to the same vendor from the last 30 days. Earlier requests keep the approvals they already had.

Requests can be in other currencies. Convert each request to EUR with the batch's rate for its currency (EUR per unit), rounded commercially to the cent, before adding anything up. If a request is in a currency we have no rate for, reject the whole batch so someone can fix the rates. Don't guess a rate.

The batch is in the order the requests were submitted: by date, and same-day requests in the order given. Return the approvals for each request, in the same order. Each list starts with `manager`, then `finance`, then `cfo`, as needed.

## Examples
Example 1. Rates: none.
- alice, vendor 7, 2025-03-01, EUR 800.00
- alice, vendor 7, 2025-03-05, EUR 300.00

Result: [manager]; [manager, finance]. The second request makes 1,100.00 with the first.

Example 2. Rates: none.
- bob, vendor 3, 2025-03-01, GBP 100.00

Result: an error, because there is no GBP rate.
