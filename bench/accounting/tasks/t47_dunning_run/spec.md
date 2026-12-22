# Ticket AR-47: Dunning run for one customer

**From:** Accounts Receivable

We are moving our dunning to the new ERP. The ERP calls a rule for each customer with the customer's open items and our dunning procedure, and prints the dunning notice from what the rule returns. Please write that rule.

The procedure has numbered levels, 1, 2, 3 and so on, in that order. Each level says from how many days overdue an item reaches it and what we charge for a notice of that level. An item is overdue by the calendar days from its due date to the date of the run.

- An item reaches the highest level whose days it has reached. But an item goes up at most one level per run: an item that was never dunned can only get level 1, and an item last dunned at level 1 can get at most level 2, however long it has been overdue. An item that stays at the level of its last dunning is dunned again at that level.
- An item that was dunned before is dunned again only when at least the procedure's interval in days has passed since its last dunning. Until then it is left off the notice.
- Items with a dunning block are never dunned, and neither are items whose open amount (the amount less what has already been paid on it) is below the procedure's minimum. Fully paid items are not in the extract.
- Items that have not reached level 1 are not dunned.

The notice lists the items that are dunned in this run, oldest due date first; items with the same due date keep the order of the extract. For each: the document number, the due date, the days overdue, the open amount and its new level. The notice has the highest level of its items, and we charge the charge of that level once per notice. The notice shows the open total, the charge and the total to pay. When nothing is dunned there is no notice: return level 0, no items, and 0.00 for the amounts.

The notice also shows the customer's tax id, but only as four stars and its last four characters. All amounts are in EUR.

## Examples
Example 1. Customer C-1001, tax id DE811234567, run on 2026-03-31. Levels: 1 from 10 days with no charge, 2 from 24 days with 5.00, 3 from 38 days with 15.00. Interval 14 days, minimum 10.00.
- INV-2, due 2026-02-28, 240.00, 40.00 paid, last dunned at level 1 on 2026-03-10
- INV-1, due 2026-03-10, 500.00, nothing paid, never dunned

INV-2 is 31 days overdue: that is level 2, and 21 days have passed since its last dunning. INV-1 is 21 days overdue: level 1. Notice: tax id ****4567, level 2; INV-2, 31 days, 200.00, level 2; INV-1, 21 days, 500.00, level 1. Open total 700.00, charge 5.00, total 705.00.

Example 2. Customer C-1002, tax id ATU63987412, run on 2026-04-15, same procedure.
- INV-7, due 2026-03-01, 80.00, nothing paid, never dunned, dunning block
- INV-8, due 2026-04-10, 120.00, nothing paid, never dunned

INV-7 is blocked and INV-8 is only 5 days overdue. No notice: tax id ****7412, level 0, no items, open total 0.00, charge 0.00, total 0.00.
