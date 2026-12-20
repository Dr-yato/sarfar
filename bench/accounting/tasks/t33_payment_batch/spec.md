# Ticket PAY-64: Checks on outgoing payment batches before release

**From:** Payment Operations

Every afternoon the ERP system builds a batch of SEPA credit transfers, and a clerk goes through it line by line before it is released to the bank. Twice this year a payment went out double, and last month the bank sent a batch back because of mistyped IBANs. Please have the system do the clerk's checks.

Every payment in the batch is either released or held back for a second look, with one reason. The clerk checks each payment in this order, and the first check that fails is the reason:

- **IBAN.** The beneficiary's IBAN must pass the check-digit test (the standard mod-97 test). The IBANs come as they were typed, with or without spaces and sometimes in lower case; that is no reason to hold a payment. The lengths and bank codes of the countries are checked by the bank, not here. Reason: `BAD_IBAN`.
- **Duplicates.** A payment to the same account, for the same amount and with the same reference as an earlier payment in the batch is held. This also applies when the earlier payment was itself held back: someone has to look at the pair. Reason: `DUPLICATE`.
- **Payment limit.** A payment over the limit for a single payment needs a second signature. Reason: `OVER_PAYMENT_LIMIT`.
- **Daily limit.** The bank lets us send payments up to a daily limit. It covers everything released on the day: what was released before this batch, plus this batch. Go through the batch in the order given. A payment that would take the day over the limit is held, and the check carries on with the next one, so a smaller payment further down can still go out. Reason: `OVER_DAILY_LIMIT`.

A payment that passes all four checks is `RELEASE`. Payments that are held do not use up the daily limit. All amounts are in EUR.

Return the decision for each payment, in the order of the batch. Then the number and the total amount of the released payments, and the number and the total amount of the held ones.

## Examples
Example 1. Payment limit 10,000.00, daily limit 50,000.00, nothing released yet today.
- DE89370400440532013000, 1,250.00, "Invoice 4711"
- DE44 5001 0517 5407 3249 31, 380.40, "Invoice 2025-118"
- DE46100500001234567891, 999.00, "Order 77"
- NL91ABNA0417164300, 12,500.00, "Machine part 2"

Result: RELEASE; RELEASE; BAD_IBAN; OVER_PAYMENT_LIMIT. Released: 2 payments, 1,630.40. Held: 2 payments, 13,499.00.

Example 2. Payment limit 10,000.00, daily limit 40,000.00, 30,000.00 already released today.
- AT611904300234573201, 6,000.00, "Rent May"
- AT611904300234573201, 6,000.00, "Rent May"
- BE68539007547034, 4,500.00, "Invoice 9"

Result: RELEASE; DUPLICATE; OVER_DAILY_LIMIT. Released: 1 payment, 6,000.00. Held: 2 payments, 10,500.00. (After the first payment the day stands at 36,000.00, and 4,500.00 more would be over 40,000.00.)
