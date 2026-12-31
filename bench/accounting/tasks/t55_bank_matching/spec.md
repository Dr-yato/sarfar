# Ticket TR-057: Match the bank statement to open invoices

**From:** Treasury

Each morning we match the bank statement to the open invoices. You get the opening and closing balance, the statement lines, the open invoices, and our two tolerances (an amount and a percentage). Go through the lines in the order of the statement; each one works with what earlier lines have left open.

- **Money out.** A line with a negative amount (fees, payments to suppliers) is matched to nothing.
- **References.** A line that names at least one invoice of the request pays the invoices it names and no others. Numbers we do not know are ignored. It pays them by due date, earliest first, not in the order in which they are named. This holds whoever pays.
- **No usable reference.** Then we go by the customer. If one of the customer's invoices has exactly the line's amount open, the line pays that one. Otherwise it pays the customer's open invoices by due date, earliest first. Without a customer, nothing is matched.
- **Ties.** Among several invoices of exactly that amount, the earliest due date wins. Wherever we go by due date, invoices with the same due date come in the order of the request.
- **Paying.** Each invoice in turn takes what is open on it, as far as the money goes. What is left over stays unapplied, however little it is: it goes to no other invoice and is no gain. An invoice settled by an earlier line takes nothing, so a double payment stays unapplied.
- **Tolerance.** If a line pays an invoice but not all of it, and what is left is within the tolerance, we write the rest off and the invoice is settled. The tolerance of an invoice is the tolerance amount or the percentage of its original amount (rounded commercially to the cent), whichever is less. An invoice that gets no money from a line is not written off by it, however little is open.

For each line return the invoices that got money, in the order paid, with the amount paid and written off, and the unapplied amount; for money out that is the whole negative amount. For each invoice, in the order of the request, return what is still open. Then the totals written off and unapplied (money in only).

## What must be refused

The whole request is refused, without a result, for any of these.

Business:
- opening balance plus all lines is not the closing balance;
- a line or an invoice number that is there twice, or one line that names a number twice;
- a line with an amount of zero;
- an open amount of zero or less, or above the original amount;
- a negative tolerance amount, or a percentage outside 0 to 100.

Bad data:
- an amount or a percentage written as a number: they are strings;
- an amount finer than a cent, or in a currency other than EUR;
- an unknown field, a field written twice, a missing field (the customer of a line may be null or left out);
- a date that does not exist, or any other value of the wrong kind.

## Examples

All with tolerances 5.00 and 1%.

Example 1. C-1 owes R-1 (1,000.00) and R-2 (400.00). A line of 1,397.00 names both: R-1 gets 1,000.00, R-2 397.00 and 3.00 are written off. A bank fee of -12.50 is matched to nothing.

Example 2. C-2 pays 250.00 without a reference and owes R-5 (600.00): 350.00 stays open.

Example 3. The closing balance is wrong by 10.00: refused.
