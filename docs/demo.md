# The missing cent: a demo in two minutes

You do not need to be able to program to follow this.

**The job.** A customer owes €1,469.06 and pays in three instalments. A bookkeeper asks an AI assistant for a small program that works out the three amounts.

## 1. A person writes the rule

Before the AI writes anything, the bookkeeper states what must always be true:

> The instalments, added up, are the total.

In a SARFAR program that is one line:

```sfr
ensures sum(result) == total
```

`ensures` means "this must hold for the answer". `sum(result)` is the instalments added up.

## 2. The AI makes a mistake

The AI divides the total by three, rounds to whole cents, and uses that amount three times:

> €1,469.06 ÷ 3 = €489.6866…, rounded €489.69

It looks right, and each instalment on its own is rounded correctly. But add them up:

> €489.69 + €489.69 + €489.69 = **€1,469.07**

That is one cent more than the customer owes. It is an easy mistake to make, and an easy one to miss when you read the program or look at the three amounts.

## 3. Without the rule, nobody notices

This is what the program prints when the rule is left out:

```console
$ sarfar run no_rule.sfr
net EUR 1234.50, with VAT EUR 1469.06
instalment 1: EUR 489.69
instalment 2: EUR 489.69
instalment 3: EUR 489.69
```

No warning. The wrong amounts go out to the customer, and the books are off by a cent that somebody has to look for later.

## 4. With the rule, the program stops

The same program, the same mistake, with the bookkeeper's line in it:

```console
$ sarfar run examples/errors/payment-split-broken.sfr
net EUR 1234.50, with VAT EUR 1469.06
error[SFR-E0105]: contract broken: `instalments` returned a value that does not meet `ensures sum(result) == total` (line 13): result = [EUR 489.69, EUR 489.69, EUR 489.69], total = EUR 1469.06
  --> examples/errors/payment-split-broken.sfr:16:5
   |
16 |     return [each, each, each]
   |     ^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Change the body of `instalments` so that `sum(result) == total` holds for the value returned here. The rule is part of the declaration: do not change it to make the body pass.
   = docs: docs/diagnostics.md#sfr-e0105
```

In plain words: *the three instalments do not add up to the total, so no instalment is given out.* The message shows the amounts and the rule they break. It also tells the AI to repair its calculation and to leave the rule alone.

## 5. The AI repairs it

The repaired program gives the left-over cents to the first instalment:

```console
$ sarfar run examples/payment_split.sfr
net EUR 1234.50, with VAT EUR 1469.06
instalment 1: EUR 489.70
instalment 2: EUR 489.68
instalment 3: EUR 489.68
```

> €489.70 + €489.68 + €489.68 = €1,469.06

## What this shows, and what it does not

- **The person writes one sentence that is true for every invoice.** They do not have to find the mistake by reading the program. The rule is checked every time the program runs, with every amount.
- **A rule catches only what it says.** Had the AI used the wrong VAT rate, the instalments would still add up to the (wrong) total, and this rule would say nothing. That needs a rule of its own.
- **Other languages can check this too.** A Python program can test the sum before it returns. In SARFAR the rule stands in the declaration of the function, apart from the code the AI writes, and runs without anyone having to call it.
- **This is an example made for the demo**, not a mistake recorded from a real AI. How often AI models make mistakes like it, in SARFAR and in Python, is what the [accounting benchmark](../bench/accounting/README.md) measures.

To see it yourself, [install SARFAR](../README.md#install-and-build-from-source) and run the last two commands above in a copy of this repository.
