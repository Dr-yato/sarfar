-- The tables of examples/warehouse.sfr, for a new and empty database:
--
--   createdb shop
--   psql shop -f examples/data/warehouse.sql

create table products (
    id             bigint primary key,
    name           text not null,
    price_amount   numeric(12, 2) not null check (price_amount > 0),
    price_currency char(3) not null default 'EUR',
    stock          bigint not null check (stock >= 0),
    since          date not null,
    note           text
);

create table orders (
    id             bigint generated always as identity primary key,
    product_id     bigint not null references products,
    quantity       bigint not null check (quantity > 0),
    total_amount   numeric(12, 2) not null,
    total_currency char(3) not null
);

insert into products (id, name, price_amount, stock, since, note) values
    (1, 'Desk', 249.00, 12, '2025-03-01', null),
    (2, 'Lamp', 39.95, 3, '2026-01-15', 'ends in spring');
