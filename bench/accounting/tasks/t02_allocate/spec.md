# Split a payment by weights

Split a payment `total` (in EUR, so always 2 decimal places) into one part per weight, in proportion to whole-number weights, so that the parts add up **exactly** to `total`.

Rules:
1. Work in cents. Each part first gets the whole number of cents of its exact share: total × weight / sum of weights, rounded toward zero.
2. The cents left over are handed out one each to the parts whose exact shares had the largest fractional remainders. When two remainders are equal, the earlier part (lower position) gets the cent first.
3. A part whose weight is 0 always gets 0.
4. A negative total (a refund) is split the same way as its absolute value, and then every part is negated. A total of 0 gives all zeros.
5. It is an error if there are no weights, if any weight is negative, or if all weights are 0.

## Examples
Example 1: total 100.00, weights [1, 1, 1] gives [33.34, 33.33, 33.33].
Example 2: total 50.00, weights [] is an error.
