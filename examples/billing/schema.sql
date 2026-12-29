-- The tables of the billing service (docs/service.md), for a new and empty
-- database:
--
--   createdb books
--   psql books -f examples/billing/schema.sql
--
-- What must hold whatever program writes is a constraint here. What needs
-- more than one row, such as "no more is paid than is open", is a rule of
-- the program, under PostgreSQL's level SERIALIZABLE.

create table customers (
    id           bigint generated always as identity primary key,
    name         text not null check (length(name) between 1 and 200),
    email        text not null unique,
    payment_days bigint not null check (payment_days between 0 and 120),
    iban         text check (iban ~ '^[A-Z]{2}[0-9]{2}[A-Z0-9]{11,30}$')
);

create table products (
    sku            text primary key,
    name           text not null check (length(name) between 1 and 200),
    price_amount   numeric(12, 2) not null check (price_amount > 0),
    price_currency char(3) not null default 'EUR' check (price_currency = 'EUR'),
    tax_rate       numeric(4, 3) not null check (tax_rate >= 0 and tax_rate < 1)
);

-- The last number given in each series. A number is taken in the transaction
-- that uses it, so one that is rolled back leaves no gap. (A sequence would.)
create table number_ranges (
    series text primary key,
    last   bigint not null check (last > 0)
);

-- Every request that was done, with what was asked and what was answered.
create table requests (
    key       text primary key check (length(key) between 8 and 100),
    entry     text not null,
    arguments text not null,
    answer    text not null
);

create table invoices (
    number       text primary key,
    customer_id  bigint not null references customers,
    issued       date not null,
    due          date not null,
    net_amount   numeric(14, 2) not null check (net_amount > 0),
    tax_amount   numeric(14, 2) not null check (tax_amount >= 0),
    gross_amount numeric(14, 2) not null,
    check (due >= issued),
    check (net_amount + tax_amount = gross_amount)
);

create table invoice_lines (
    invoice      text not null references invoices,
    position     bigint not null check (position > 0),
    sku          text not null references products,
    description  text not null,
    quantity     bigint not null check (quantity > 0),
    price_amount numeric(12, 2) not null,
    tax_rate     numeric(4, 3) not null,
    net_amount   numeric(14, 2) not null,
    tax_amount   numeric(14, 2) not null,
    primary key (invoice, position),
    check (net_amount = price_amount * quantity)
);

create table payments (
    id        bigint generated always as identity primary key,
    invoice   text not null references invoices,
    received  date not null,
    amount    numeric(14, 2) not null check (amount > 0),
    reference text not null
);

create table credit_notes (
    number       text primary key,
    invoice      text not null references invoices,
    issued       date not null,
    reason       text not null check (length(reason) > 0),
    net_amount   numeric(14, 2) not null check (net_amount > 0),
    tax_amount   numeric(14, 2) not null check (tax_amount >= 0),
    gross_amount numeric(14, 2) not null,
    check (net_amount + tax_amount = gross_amount)
);

create table credit_lines (
    credit_note text not null references credit_notes,
    invoice     text not null,
    position    bigint not null,
    quantity    bigint not null check (quantity > 0),
    net_amount  numeric(14, 2) not null,
    tax_amount  numeric(14, 2) not null,
    primary key (credit_note, position),
    foreign key (invoice, position) references invoice_lines
);

create table refunds (
    id      bigint generated always as identity primary key,
    invoice text not null references invoices,
    paid_on date not null,
    amount  numeric(14, 2) not null check (amount > 0),
    iban    text not null
);

-- What is open on each invoice. Below zero the customer has money to get
-- back: a credit note came after the payment. A program reads an amount from
-- two columns, so each has its currency beside it.
create view balances as
select number, customer_id, issued, due,
       gross as gross_amount, 'EUR' as gross_currency,
       credited as credited_amount, 'EUR' as credited_currency,
       paid as paid_amount, 'EUR' as paid_currency,
       refunded as refunded_amount, 'EUR' as refunded_currency,
       gross - credited - paid + refunded as open_amount, 'EUR' as open_currency
from (
    select number, customer_id, issued, due, gross_amount as gross,
           coalesce((select sum(gross_amount) from credit_notes where invoice = i.number), 0) as credited,
           coalesce((select sum(amount) from payments where invoice = i.number), 0) as paid,
           coalesce((select sum(amount) from refunds where invoice = i.number), 0) as refunded
    from invoices as i
) as sums;
