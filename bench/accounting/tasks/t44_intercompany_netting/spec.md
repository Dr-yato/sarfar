# Ticket TR-77: Monthly intercompany netting through the netting centre

**From:** Group Treasury

Our group companies invoice each other all month for goods, services and fees. Instead of paying every one of these invoices separately, we settle them once a month through a netting: each company's receivables from the other companies are set against its payables to them, and only the difference moves. All settlements go through the netting centre, which is Group Treasury, itself a company of the group. A company that owes more than it is owed pays the difference to the netting centre, and the netting centre pays each company that is owed more than it owes. No company pays another company directly.

You get the settlement date, the company code of the netting centre, the companies that take part, and the open intercompany items from our IC hub. Each item shows the company that issued it (the creditor), the company that owes it (the debtor), its due date, its amount, and what has already been paid on it outside the netting.

- An item is netted when it is due on or before the settlement date. Items due later wait for next month's netting.
- Only what is still open is netted: the amount less what has already been paid. An item that is already paid in full is not part of the netting.
- A credit note is an item with a negative amount: it reduces what the debtor owes the creditor. A company's receivables are the open amounts of the netted items it issued, and its payables those of the netted items it owes, credit notes included, so either can come out below zero.
- Items in dispute stay out of the netting until the dispute is settled.
- Some group companies do not take part in the netting yet. An item with such a company on either side is settled the usual way, outside the netting.

For each company that takes part, in order of company code, give its receivables and its payables in the netting and its net position, which is the receivables less the payables: positive means the company receives money. List every company that takes part, also one with nothing to net. Then the settlement payments, in order of the company code of the company that pays the netting centre or is paid by it, each with the payer, the payee and the amount. A company with a net position of zero makes no payment, and neither does the netting centre for its own position. Last, the number of items netted, the total paid in to the netting centre and the total it pays out. All amounts are in EUR.

## Examples
Example 1. Settlement date 2026-06-30, netting centre GT00. Taking part: DE10, FR20, NL30, GT00.
- IC-1001: DE10 invoiced FR20 50,000.00, due 2026-06-15.
- IC-1002: FR20 invoiced NL30 30,000.00, due 2026-06-20.
- IC-1003: NL30 invoiced DE10 10,000.00, due 2026-06-25.

Result. Positions (receivables, payables, net): DE10 50,000.00, 10,000.00, 40,000.00; FR20 30,000.00, 50,000.00, -20,000.00; GT00 0.00, 0.00, 0.00; NL30 10,000.00, 30,000.00, -20,000.00. Payments: GT00 pays DE10 40,000.00; FR20 pays GT00 20,000.00; NL30 pays GT00 20,000.00. 3 items netted; paid in 40,000.00, paid out 40,000.00.

Example 2. Settlement date 2026-07-31, netting centre GT00. Taking part: DE10, FR20, GT00.
- IC-2001: DE10 invoiced FR20 12,000.00, due 2026-07-10, of which 2,000.00 is already paid.
- IC-2002: FR20 invoiced DE10 4,500.00, due 2026-08-15.
- IC-2003: FR20 invoiced DE10 1,500.00, due 2026-07-28.

Result. Positions: DE10 10,000.00, 1,500.00, 8,500.00; FR20 1,500.00, 10,000.00, -8,500.00; GT00 0.00, 0.00, 0.00. Payments: GT00 pays DE10 8,500.00; FR20 pays GT00 8,500.00. 2 items netted (IC-2002 waits for August); paid in 8,500.00, paid out 8,500.00.
