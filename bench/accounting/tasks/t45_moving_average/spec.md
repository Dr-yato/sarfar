# Ticket MM-45: Stock values at the moving average price

**From:** Inventory Accounting

Our raw materials are valued at the moving average price. The new warehouse interface sends us the stock movements of one material for a month, and we need the stock value it should have after each movement, so that we can compare it with what the ERP posted. The document gives the stock at the start of the month (units and value) and the movements.

- **Goods receipts.** A receipt adds its units and its value at the purchase order price (the `amount` of the receipt) to the stock.
- **Goods issues.** An issue takes units out at the average price of the moment: the stock value × units issued / units in stock, rounded commercially to the cent. Don't round the average price first. An issue for more units than we have in stock at that moment means the counts are wrong: reject the whole month.
- **Invoices.** The supplier's invoice comes later and is always for the whole quantity of one receipt (`receipt` names it). When its amount differs from the receipt's value, the difference belongs to the units of that receipt. If we still hold at least as many units in stock as the receipt brought in, the whole difference goes to the stock. If we hold fewer, because part of the material has already been issued, only the share for the units in stock goes to the stock: the difference × units in stock / units received, rounded commercially to the cent. The rest of the difference goes to the price difference account. If the stock is empty, all of it goes there. An invoice changes the value, never the units.

The warehouse sends the movements in the order they were entered, which is not always the order of posting: an invoice is sometimes entered a few days late with its real posting date. Work through the movements by posting date; movements with the same posting date keep the order of the document. Return one line per movement, in that order: its document number, what it changed in the stock value (an issue takes value out, so its change is negative), what it put on the price difference account (0.00 for receipts and issues), and the units, value and average price of the stock after it. The average price is the stock value / units, rounded commercially to the cent; when no units are left there is no average price (null).

Then return the totals: the value of all issues (as a positive amount), the total put on the price difference account, and the closing units and value. All amounts are in EUR.

## Examples
Example 1. Material RM-100, opening stock 100 units worth 1,000.00. Receipt GR-1 on 2026-03-02: 50 units, 500.00. Issue GI-1 on 2026-03-09: 60 units. Invoice IV-1 for GR-1 on 2026-03-12: 550.00.
After GR-1: change 500.00, 150 units, 1,500.00, average 10.00. After GI-1: 1,500.00 × 60 / 150 = 600.00 out, so change -600.00, 90 units, 900.00, average 10.00. IV-1 is 50.00 above the receipt; we still hold 90 units, at least the 50 received, so all 50.00 goes to the stock: change 50.00, price difference 0.00, 90 units, 950.00, average 10.56. Totals: issues 600.00, price differences 0.00, closing 90 units worth 950.00.

Example 2. Material RM-200, opening stock 10 units worth 45.00. Issue GI-7 on 2026-04-01: 10 units. Receipt GR-8 on 2026-04-03: 20 units, 100.00. Issue GI-9 on 2026-04-06: 3 units.
After GI-7: change -45.00, 0 units, 0.00, no average price. After GR-8: change 100.00, 20 units, 100.00, average 5.00. After GI-9: change -15.00, 17 units, 85.00, average 5.00. Totals: issues 60.00, price differences 0.00, closing 17 units worth 85.00.
