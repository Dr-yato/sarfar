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
    iban         text check (iban ~ '^[A-Z]{2}[0-9]{2}[A-Z0-9]{11,30}$'),
    -- How often it was set. A person who says yes to a payment is shown this
    -- beside the last digits, which another account can have too.
    iban_version bigint not null default 0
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
    price_amount numeric(12, 2) not null check (price_amount > 0),
    tax_rate     numeric(4, 3) not null,
    net_amount   numeric(14, 2) not null,
    tax_amount   numeric(14, 2) not null check (tax_amount >= 0),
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
    net_amount  numeric(14, 2) not null check (net_amount > 0),
    tax_amount  numeric(14, 2) not null check (tax_amount >= 0),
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

-- An invoice and a credit note are the sum of their lines when they are
-- committed. As no line is worth nothing, none can be added later either.
create function lines_add_up() returns trigger language plpgsql as $$
declare
    document text := to_jsonb(new) ->> tg_argv[0];
begin
    if tg_argv[1] = 'invoice' then
        perform from invoices as i
        where i.number = document and (i.net_amount, i.tax_amount) =
              (select sum(l.net_amount), sum(l.tax_amount) from invoice_lines as l where l.invoice = document);
    else
        perform from credit_notes as n
        where n.number = document and (n.net_amount, n.tax_amount) =
              (select sum(l.net_amount), sum(l.tax_amount) from credit_lines as l where l.credit_note = document);
    end if;
    if not found then
        raise exception 'the lines of % do not add up to it', document using errcode = 'check_violation';
    end if;
    return null;
end $$;

create constraint trigger adds_up after insert on invoices
    deferrable initially deferred for each row execute function lines_add_up('number', 'invoice');
create constraint trigger adds_up after insert on invoice_lines
    deferrable initially deferred for each row execute function lines_add_up('invoice', 'invoice');
create constraint trigger adds_up after insert on credit_notes
    deferrable initially deferred for each row execute function lines_add_up('number', 'credit note');
create constraint trigger adds_up after insert on credit_lines
    deferrable initially deferred for each row execute function lines_add_up('credit_note', 'credit note');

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
