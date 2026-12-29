-- What the service may do to the tables of schema.sql, for the user `clerk`
-- it connects as. The person who runs the database runs this once:
--
--   createuser --pwprompt clerk
--   psql books -f examples/billing/rights.sql
--
-- No table can be deleted from, and nothing can be changed but an account
-- number, with how often it was set, and the last number of a series. So an
-- invoice that is written stays as it is, whatever a program does: a line
-- added to it later would no longer add up (`lines_add_up` in schema.sql).

grant select, insert on
    customers, products, number_ranges, requests, invoices, invoice_lines,
    payments, credit_notes, credit_lines, refunds
to clerk;
grant select on balances to clerk;
grant update (iban, iban_version) on customers to clerk;
grant update (last) on number_ranges to clerk;
