# Ticket INV-77: FIFO cost of sales and closing stock for the spare parts warehouse

**From:** Inventory Accounting

We value our spare parts first in, first out. The warehouse system books cost of sales at the latest purchase price, and our auditors have asked us to fix it before year end. Please work out the month for one article from its stock movements, which come in the order they happened:

- **Purchases.** Each purchase is a lot: a number of units and the invoice amount we paid for the lot (net). The opening stock comes in as the first lot. A lot's unit cost is its invoice amount divided by its units. Don't round the unit cost.
- **Sales.** A sale takes units from the oldest lot that still has units, then from the next one, and so on. The cost of the units taken from a lot is units × that lot's unit cost, rounded commercially to the cent. When a sale takes the last units of a lot, it takes whatever value is still left in that lot instead, so that a lot that is used up leaves no stray cents in the stock account.
- We never sell stock we don't have. If a sale is for more units than are in stock, reject the whole month so that the warehouse can check the counts.
- **Customer returns.** Returned units go back on the shelf as a new lot, at the moment of the return. Each return says which sale it belongs to. We value it at that sale's average cost: the cost of the sale × units returned / units sold, rounded commercially to the cent. That value is the new lot's value and comes off the cost of sales.

Return the cost of each sale, in the order of the sales; the cost of sales for the month (the sales less the returns); and the closing stock in units and its value. The purchases, opening stock included, must always come to exactly the cost of sales plus the closing stock. All amounts are in EUR.

## Examples
Example 1.
- purchase P1: 10 units for 50.00
- purchase P2: 10 units for 60.00
- sale S1: 15 units

Result: sale costs 80.00. Cost of sales 80.00. Closing stock 5 units, value 30.00.

Example 2.
- purchase P1: 4 units for 20.00
- purchase P2: 6 units for 36.00
- sale S1: 6 units
- return of 2 units from sale S1

Result: sale costs 32.00. Cost of sales 21.33. Closing stock 6 units, value 34.67. (The return is worth 32.00 × 2 / 6 = 10.67.)
