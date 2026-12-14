# Ticket SHOP-341: Invoice figures for web shop checkouts

**From:** Accounting (web shop)

Our web shop sells to consumers, and all our prices include VAT. Most items are at 19%; books and food are at 7%. The shop system will soon send us each checkout directly, so please have it work out the invoice figures the way we do it by hand today.

- **Coupons** such as "10% off" are a price reduction on the goods; they never apply to shipping. We work out the coupon amount on the goods total at each VAT rate, round that amount commercially to the cent, and take it off.
- **Discount vouchers** for a fixed amount, such as "€10 off your order", are also a price reduction on the goods, so they lower the VAT too. They come off after the coupon. We split a voucher between the two rates in proportion to the goods at each rate (after the coupon): the 7% share is rounded commercially to the cent and the rest goes on 19%, so the shares add up to the voucher exactly. A voucher can bring the goods down to zero but no further; any part of it that is not used is lost.
- **Shipping** is the fee given in the checkout, invoiced at 19% as agreed with our tax adviser. Shipping is free when the goods come to 50.00 or more after the coupon and the voucher.
- **Gift cards** are not a discount. The customer paid for the card earlier, so it is a means of payment: it changes neither the invoice nor the VAT, only how much is still to pay. A gift card pays as much of the invoice as it can; whatever is left stays on the card.

The VAT is contained in the gross amounts. Work it out per rate on the invoice totals, not per item: gross × rate / (100 + rate), rounded commercially to the cent. The net amount is the gross amount less the VAT.

Return the net amount and the VAT at 19%, the net amount and the VAT at 7%, the invoice total (gross), and the amount the customer still has to pay. All amounts are in EUR.

## Examples
Example 1. Two T-shirts at 12.90 (19%) and one book at 9.99 (7%); coupon 10%; no voucher; shipping fee 4.95; no gift card.

Result: net 23.67 and VAT 4.50 at 19%; net 8.40 and VAT 0.59 at 7%; invoice total 37.16; still to pay 37.16.

Example 2. One pair of headphones at 59.00 (19%) and two bags of coffee at 7.49 (7%); no coupon; voucher 10.00; shipping fee 4.95; no gift card.

Result: net 42.87 and VAT 8.15 at 19%; net 12.11 and VAT 0.85 at 7%; invoice total 63.98; still to pay 63.98.
