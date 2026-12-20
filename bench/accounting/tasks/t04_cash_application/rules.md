# t04 rules (never shown to the model)

| Rule | What it says | Where it comes from | Could go either way? |
|---|---|---|---|
| R1 | Open credit notes are added to the payment, and the combined funds settle the invoices. | Ticket ("use up any credit notes … together with the payment") | No. Using credits on the oldest invoices first or alongside the cash gives the same output, because the output does not separate cash from credit. |
| R2 | Invoices are settled oldest invoice date first. On the same date, the lower number goes first. | Ticket | No |
| R3 | A discount is allowed when the payment date is no more than `discount_days` calendar days after the invoice date, so the last day counts. | Standard practice for "2% within 10 days" (2/10 net 30). | **Flag: yes.** Some read "within 10 days" as fewer than 10 days, and some count from the day the invoice was received. One hidden test sits exactly on day 10. |
| R4 | Discount = invoice amount × percent, rounded to the cent half away from zero. | Ticket ("the usual commercial way" means commercial rounding, half up) | Mild. A reader used to banker's rounding might use half-even. One hidden test depends on it. |
| R5 | The discount is taken on the invoice's full amount. | Standard practice: a cash discount applies to the invoice total. | No. Only one amount is given. |
| R6 | When the funds cover the amount less the discount, the invoice is settled: applied = amount − discount. | Ticket | No |
| R7 | When the funds cannot settle the oldest open invoice, all remaining funds go on it as a part payment, with no discount, and nothing goes to later invoices. | Ticket ("put what is left on it"; "a part payment does not earn the discount") | No. Skipping to a later, smaller invoice would contradict "oldest first". |
| R8 | A late payment gets no discount, so the full amount is needed to settle. | Ticket and R3 | No |
| R9 | Funds left after all invoices stay on account, including any unused credit. | Ticket | No |
| R10 | An invoice that receives nothing is not listed. | Ticket | No |
| R11 | Days are calendar days: leap years, month ends and year ends. | Standard practice | No |
