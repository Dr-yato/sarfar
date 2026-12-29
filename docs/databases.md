# Databases (v0.86)

A program can read and change a PostgreSQL database. The SQL is written out in the program and checked with it, the values go beside it and never into it, the rows arrive as the types the program declares, and what belongs together is kept together or not at all. Which database that is, is said by the person who runs the program, not by the program.

[`examples/warehouse.sfr`](../examples/warehouse.sfr) takes orders against a stock, over the tables of [`examples/data/warehouse.sql`](../examples/data/warehouse.sql). This is its entry:

```sfr
@allow(db_write: "shop")

@entry
place_order(product_id: int, quantity: int) -> Result[Order, string]
    requires quantity > 0 && quantity <= 1000
{
    return db_transaction("shop", fn() -> Result[Order, string] {
        found: Option[Product] := db_query_optional("shop", "select id, name, price_amount, price_currency, stock, since, note from products where id = $1", product_id)?
        match found {
            None {
                return Result.Err(error: "there is no product {product_id}")
            }
            Some(product) {
                if product.stock < quantity {
                    return Result.Err(error: "only {product.stock} of `{product.name}` left")
                }
                total := order_total(product.price, quantity)
                db_execute("shop", "update products set stock = stock - $2 where id = $1", product_id, quantity)?
                return db_query_one("shop", "insert into orders (product_id, quantity, total_amount, total_currency) values ($1, $2, $3, $4) returning id, product_id, quantity, total_amount, total_currency", product_id, quantity, amount(total), currency(total))
            }
        }
    })
}
```

And this is a run of the program:

```text
$ createdb shop && psql -q shop -f examples/data/warehouse.sql
$ sarfar run examples/warehouse.sfr --allow-db-write 'shop=postgres://clerk@localhost/shop?password_file=clerk.pw'
Desk: EUR 249.00, 12 in stock
Lamp: EUR 39.95, 3 in stock
Result.Ok(value: Order(id: 1, product_id: 1, quantity: 10, total: EUR 2365.50))
Result.Err(error: "only 3 of `Lamp` left")
Result.Err(error: "there is no product 7")
2 desks left
```

[service.md](service.md) goes through a whole service, `examples/billing`, from an empty database to calls over HTTP and from an AI agent.

## The grant

Without a grant a program that uses a database does not start:

```console
$ sarfar run examples/warehouse.sfr
error[SFR-E0076]: `@allow(db_write: "shop")` is not granted, so the program did not start
  --> examples/warehouse.sfr:10:1
   |
10 | @allow(db_write: "shop")
   | ^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Run it with `--allow-db-write shop=postgres://USER@localhost/DATABASE`, with the user and the database of your server; `?password_file=FILE` or `?password_env=NAME` at the end says where a password is (docs/databases.md).
   = docs: docs/diagnostics.md#sfr-e0076
```

| Flag | Meaning |
| --- | --- |
| `--allow-db-read NAME=URL` | The program may read the database it calls `NAME`. The database itself refuses every change. |
| `--allow-db-write NAME=URL` | The program may read and change it. |
| `--db-seconds N` | How long connecting may take, and then each statement: 30 by default, at most 86400. |
| `--db-plain-host HOST` | Let a grant name a server on `HOST`, another machine. There is no TLS: see below. |

`run`, `call`, `serve`, and `test` take them, and each may be repeated, `--db-seconds` excepted, for as many databases as the program names. The address is `postgres://USER@HOST[:PORT]/DATABASE`, or, for a Unix socket in the directory `DIR`, `postgres://USER@/DATABASE?host=DIR` (`postgres://USER@:PORT/DATABASE?host=DIR` for another port than 5432). A character with a meaning of its own is written as `%` and two hexadecimal digits. What does not have this form is refused, and the message does not repeat the grant.

**The password** is never in the address, because every process of a machine can read a command line. An address that holds one is refused. It is named by where it is:

- `?password_file=FILE`: the file holds the password alone, on one line;
- `?password_env=NAME`: the variable holds it.

It is read once, before the program is, and from then on no program of the run can get at it: `read_file` refuses the file, any other file that holds a password of 16 characters or more, and the files in which Linux shows a process's environment, `env` refuses the variable, whatever `--allow-env` grants, and no message, log, or JSON output has a place for it. It has printable ASCII characters only.

**The server proves itself too.** SARFAR speaks SCRAM-SHA-256, in which the password never crosses the connection and the server has to show that it knows it. A server that asks for the password as plain text or as MD5 gets nothing, and neither does one that asks for none though the grant names one: it may be another server. A user the server takes without a password (`trust`, `peer`) is granted without one.

**There is no TLS**, because the standard library has none and SARFAR takes no dependency for it. So a server that is not on this machine is refused when the command starts:

```console
$ sarfar run examples/warehouse.sfr --allow-db-write shop=postgres://clerk@db.example/shop
error: the server of the database `shop` is at `db.example`, which is not this machine, and SARFAR has no TLS: everything the program sends and reads would cross the network in plain text. Reach the server through a tunnel that ends on this machine (`ssh -L`, `stunnel`), or, on a network you trust, say so with `--db-plain-host db.example`
note: run `sarfar --help` for usage.
```

The addresses `localhost` stands for are looked at again when the connection is made: one that is not a loopback address gets nothing. With `--db-plain-host` everything but the password can be read, and changed, by whoever sits on the way.

## The declaration

A file that calls a database says so in its first lines, whatever else it declares, with and without `--strict`:

```sfr
@allow(db_read: "shop")      // db_query and its kin, reading
@allow(db_write: "ledger")   // the same, and changes
```

The name is always there and always written out, so the first lines of the file you run say every database the program can reach. A call without the declaration, a change under `db_read`, and a declaration nothing needs are `SFR-E0075`. An imported file declares its own, and the file you run covers it, as for files ([security.md](security.md), "Declared capabilities"). A grant to write is narrowed to reading where the program declares only `db_read`.

**Reading only is enforced by the database.** Every transaction of a program that declares `db_read` begins with `READ ONLY`, and PostgreSQL refuses any change of a table or a sequence in it, also one made by a function that a `select` calls. The checker looks at the first word of the SQL for a clearer message, and nothing depends on that.

## The calls

| Call | Result |
| --- | --- |
| `db_query(name, sql, values...)` | `Result[[T], string]`: every row, in the order the database gave them |
| `db_query_one(name, sql, values...)` | `Result[T, string]`: exactly one row; none, or more, is an `Err` |
| `db_query_optional(name, sql, values...)` | `Result[Option[T], string]`: one row or `None`; more is an `Err` |
| `db_execute(name, sql, values...)` | `Result[int, string]`: how many rows a statement changed that returns none |
| `db_transaction(name, function)` | What the function returned, a `Result[T, string]`: see "Transactions" |

`T` is the type of the place the result goes to, as for `from_json`:

```sfr
items: [Product] := db_query("shop", "select ...")?
lamp: Result[Product, string] := db_query_one("shop", "select ...")
count: int := db_query_one("shop", "select count(*) from orders")?
return db_query("shop", "select ...")          // in a function that returns Result[[Product], string]
```

**The SQL is one literal.** Not a variable, not a sum of texts, and not a text with `{...}` in it: that is `SFR-E0124`, before the program runs. So no value a program gets from anywhere can become a part of a statement, and a reviewer reads every statement a program can send (`sarfar check --strict` lists them). A choice between two statements is an `if` with both written out. A `{` that belongs to the SQL is written `\{`, as in every text.

A statement that is longer than a line goes over several, between `"""` (v0.92). The indentation is not part of it, and `sarfar db check` shows a mistake at its line:

```sfr
overdue: [Unpaid] := db_query("books", """
    select b.number, c.name as customer, b.due, b.open_amount, b.open_currency
    from balances as b join customers as c on c.id = b.customer_id
    where b.due < $1 and b.open_amount > 0
    order by b.due, b.number
    """, on)?
```

**The values follow it**, one for each of `$1`, `$2`, and so on, and are sent beside the statement. The checker compares their number. `where id = any($1)` and other lists have no parameter of their own yet: send `to_json(ids)` and write `where id in (select value::bigint from json_array_elements_text($1::json))`.

**What a statement may be**: one `select`, `values`, `table`, `insert`, `update`, `delete`, or `merge`, or a `with` that ends in one. A `select ... into`, which makes a table, is refused like `create table`. Transactions are `db_transaction`. Tables are made and changed by the people who run the database, with the tools they have for it.

## Types

| SARFAR | From a column of the type | As a value, sent as |
| --- | --- | --- |
| `int` | `smallint`, `integer`, `bigint` | `bigint` |
| `decimal` | `numeric` | `numeric` |
| `string` | `text`, `varchar`, `char` | `text` |
| `date` | `date` | `date` |
| `bool` | `boolean` | `boolean` |
| `float` | `double precision` | `double precision` |
| `money`, `money[EUR]` | two columns, `numeric` and text: see below | not sent whole: `amount(m)`, `currency(m)` |
| `Option[T]` | the same, or `NULL` | the same, or `NULL` for `None` |
| `secret[T]` | the same; a secret from then on | never (`SFR-E0117`) |

A row is read into one of these, when it has one column, or into a struct, as strictly as `from_json` reads an object ([json.md](json.md)):

- **Every column has its field, and every field its column**, by exactly the same name. `select price as unit_price` renames one. A field's default does not stand in for a missing column.
- **`NULL` goes only into an `Option`.**
- **Nothing is rounded or cut.** A `numeric` with more than 18 places or too many digits, `NaN`, and a date before year 1 or after 9999 are an `Err`. So a quotient or an average, which PostgreSQL gives up to 20 places, is rounded in the query: `round(avg(price), 2)`. `numeric` never passes through a `float`, and a `double precision` comes with every digit it has, whatever `extra_float_digits` the server, the database, or the user is set to.
- **A field `price` of the type `money` reads two columns**, `price_amount` and `price_currency`. An amount finer than its currency, an unknown code, or, for `money[EUR]`, another currency is an `Err`.
- **An `invariant` of the struct is checked for every row.** A row that breaks it is an `Err`, and the program never holds the value.
- **Any other type is turned into one of these by the query**: `id::text` for a `uuid`, `made_at::date` or `made_at::text` for a `timestamp`, `lines::text` and then `from_json` for `jsonb`. The message says which cast to write.

Whether the columns fit is known before the statement runs, so a query with a wrong name changes nothing. The message names the column, its type, and the type wanted, and the row of a bad value:

```text
the column `stock` is of the type numeric, and the field `stock` of `Product` is `int`, read from smallint, integer, or bigint: change the type, or write `stock::bigint` in the query where the database can convert it
$[0].note: NULL, where only an `Option` may be missing: declare the type as an `Option`, or leave such rows out of the query
```

**What the database does with a value is the database's.** A `19.999` inserted into a `numeric(12, 2)` column is rounded by PostgreSQL, without a word. Round in the program, where the rule has a name and a record, or use a `check` of the table.

## Checking the statements before the program runs (v0.91)

`sarfar check` knows no table, so a column that is not there is an `Err` when the statement runs. `sarfar db check` asks the database first. It takes every statement of the program, has PostgreSQL read and describe each one, and compares the answer with the types of the program. **No statement of the program is executed, and nothing of the program runs.**

[`examples/errors/stale-columns.sfr`](../examples/errors/stale-columns.sfr) passes `sarfar check`. Against the tables of the warehouse:

```text
$ sarfar db check examples/errors/stale-columns.sfr --allow-db-read 'shop=postgres://clerk@localhost/shop?password_file=clerk.pw'
database shop: 3 statements, none executed: 0 fit, 3 do not fit
1 warning
error[SFR-E0134]: the column `stock` is of the type bigint, and the field `stock` of `Shelf` is `decimal`, read from numeric: change the type, or write `stock::numeric` in the query where the database can convert it
  --> examples/errors/stale-columns.sfr:17:29
   |
17 |     return db_query("shop", "select id, stock, note from products where stock = 0")
   |                             ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = expected type: decimal
   = actual type: bigint, read as int
   = suggested fix: Declare the field as the column is, `stock: int`, or, if the field is right, have the query convert the column, `stock::numeric as stock`.
   = docs: docs/diagnostics.md#sfr-e0134

warning[SFR-E0135]: the column `note` may be NULL, which would be an `Err` for the whole query, and the field `note` of `Shelf` is no `Option`. The table `products` allows NULL in `note`; whether this query can give such a row is not known
  --> examples/errors/stale-columns.sfr:17:29
   |
17 |     return db_query("shop", "select id, stock, note from products where stock = 0")
   |                             ^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = expected type: Option[string]
   = actual type: string
   = suggested fix: Declare the field as an `Option`, `note: Option[string]`, or leave such rows out of the query, `where note is not null`. If the query leaves them out already, nothing is wrong.
   = docs: docs/diagnostics.md#sfr-e0135

error[SFR-E0133]: the database `shop` takes a value of the type date for `$1`, and this one, of the type `string`, is sent as text: SQLSTATE 42883: operator does not exist: date >= text
  --> examples/errors/stale-columns.sfr:22:76
   |
22 |     return db_query("shop", "select name from products where since >= $1", day)
   |                                                                            ^^^
   |
   = expected type: date
   = actual type: string
   = suggested fix: Pass a value of the type `date`, or have the SQL convert it, `$1::date`.
   = docs: docs/diagnostics.md#sfr-e0133

error[SFR-E0133]: the database `shop` does not take this statement: SQLSTATE 42703: column "stok" does not exist
  --> examples/errors/stale-columns.sfr:27:46
   |
27 |     return db_query_optional("shop", "select stok from products where name = $1", name)
   |                                              ^^^^
   |
   = suggested fix: The database says: Perhaps you meant to reference the column "products.stock".
   = docs: docs/diagnostics.md#sfr-e0133
```

It is a command of its own, and not a flag of `sarfar check`, because `check` speaks to nobody and gives the same answer everywhere, and this answer holds for one database as its tables are now. It takes the grants of `run`. `--allow-db-read` is enough for a program that writes too, since nothing is written; with `--allow-db-write` it does the same. Without the grant nothing is asked:

```console
$ sarfar db check examples/warehouse.sfr
error[SFR-E0076]: the database `shop` is not granted, so nothing was checked
  --> examples/warehouse.sfr:10:1
   |
10 | @allow(db_write: "shop")
   | ^^^^^^^^^^^^^^^^^^^^^^^^
   |
   = suggested fix: Check it with `--allow-db-read shop=postgres://USER@localhost/DATABASE`, with the user and the database of your server; `?password_file=FILE` or `?password_env=NAME` at the end says where a password is (docs/databases.md). To read is enough, also for a program that writes: no statement of it is executed.
   = docs: docs/diagnostics.md#sfr-e0076
```

**What is checked**: every call of `db_query`, `db_query_one`, `db_query_optional`, and `db_execute` in the file and the files it imports, also in functions that nothing calls, in tests, and in generic functions. The type of a row and the types of the values are always known, because the checker takes no statement whose types depend on a type parameter.

| Id | What the database said |
| --- | --- |
| `SFR-E0133` | It does not take the statement: a wrong name, a syntax error, or a value of the wrong type. The place is the word in the SQL, or the value. |
| `SFR-E0134` | The rows do not fit: the number, names, and types of the columns by the rules of "Types" above, a query that returns no rows, or a `db_execute` that does. |
| `SFR-E0135` | A warning: a column may be `NULL`, and the program reads it into something that is no `Option`. |
| `SFR-E0136` | The statement changes a table, or locks rows of one, in a file that declares only `db_read`. |
| `SFR-E0137` | The database could not be asked. This is no finding about the program. |

All problems of a statement are told at once, up to 20: a value of the wrong type does not hide a wrong column. The fix names the field to write (`stock: int`), the cast (`status::text as status`), or what the server proposes. A name that SQL would read as something else is in quotes there, `"user"::text as "user"`, since `user` alone is the user of the session; and where the query computes the column or names it itself, the fix has `(…)` for what the query gives now, `(…)::numeric as total`.

**Why `NULL` is a warning.** The catalogue says whether a table's column may hold `NULL`. It does not say whether this query can return such a row: a `where note is not null` leaves them out, and an outer join makes a `NULL` of a column that has none. So a warning can be wrong, and where there is none a `NULL` can still come: nothing is known of a value that the query computes, or of a column of a view. Money is read from two columns, and only one of them `NULL` is an `Err` also for an `Option[money]`: where the table allows that, the warning comes for both types, and the fix is two fields, `net_amount: Option[decimal]` and `net_currency: string`.

**What a statement changes** is not guessed from its text. While PostgreSQL reads a statement it locks the tables, those to be changed in another mode than those to be read, and `pg_locks` shows it: through `with`, through a view that can be written to, and through a rule. What a function does that the statement calls is not known to anybody before it runs.

**For a program that is written**: `--output json` has, for each statement, the columns with their types and `row`, a struct that takes the rows; `--structs` prints the structs. So write the query first, with any struct, and take the struct that comes back:

```text
$ sarfar db check examples/errors/stale-columns.sfr --structs --allow-db-read "$GRANT" 2>/dev/null
// examples/errors/stale-columns.sfr:17:29: `db_query` in `empty_shelves`
struct Shelf {
    id: int,
    stock: int,
    note: Option[string]
}

database shop: 3 statements, none executed: 0 fit, 3 do not fit
1 warning
```

A name of a column that no field can have, such as `?column?`, gives no struct: name the column with `as`. A column of a type SARFAR does not read is a `string` with a comment that says what to select. A plain `money` is proposed for `net_amount` and `net_currency`, and `money[EUR]` where the program's struct has it; where only one of the two may be `NULL` they stay two fields. It is a list of fields and no more: an `invariant` or a default of the struct in the program is not in it, so change the fields there and keep the rest.

**Exit codes**: 0 when every statement was checked and fits, warnings or not; 1 when one does not fit, or the program does not check; 3 when one was not checked, whatever else was found, so that a server that is down never looks like a program that is right.

**What is sent to the server**, for each statement: `BEGIN ... READ ONLY`, the statement in the messages `Parse` and `Describe`, which read it, questions of SARFAR's own to `pg_catalog`, and `ROLLBACK`. The message that would run it, `Execute`, is not sent for a statement of the program, nor is `Bind`, in which PostgreSQL would plan it and compute functions that are marked `immutable`. A function of the database is called in one case: PostgreSQL turns a literal into its type while it reads the statement, and where the type is an array or a row type with a domain in it, `'{1,2}'::code[]`, it holds the value against the `check` of the domain, with whatever function that `check` names. The same holds for every client that prepares such a statement. The function runs in the transaction that may only read, within `--db-seconds`; what it does outside of a transaction, such as a call to another server, is not undone. While a statement is read its tables are locked as a program that sends it would lock them, for as long as the exchange takes. That stops nobody who reads and writes; it can wait for somebody who changes the table, and then ends with `--db-seconds`. Were the check stopped in the middle, the server would end its session, and with it the locks, after the same time (`idle_in_transaction_session_timeout`). A standby answers as well as the server it follows.

**What it does not find**: a right that the user lacks, which PostgreSQL asks for only when the statement runs; a value that is out of range, breaks a constraint, or has more digits than a `decimal` or its currency takes; how many rows there are; what PostgreSQL finds only when it plans a statement, such as an `on conflict (name)` for which the table has no unique constraint; and everything that changes between the check and the run. The run checks the columns again, always.

## Errors

A call returns an `Err` for whatever happens at the server or on the way to it; only a limit of the run, or a mistake of the program (`SFR-E0127`), stops the program. The text says what it was:

- `SQLSTATE 23505: duplicate key value violates unique constraint "u" (database `shop`)`: the server refused the statement. The code comes first and has five characters, so a program can ask for one: `starts_with(error, "SQLSTATE 23505")`. The codes are in PostgreSQL's manual, appendix A.
- `the database `shop` cannot be used: ...`: no connection, a wrong password, a server that is too slow or does not speak the protocol. So ends also a session that a statement set to another `client_encoding` than UTF8, or to `standard_conforming_strings = off`: texts would be stored and read wrong from then on.
- anything else: the rows do not fit the type, there were none or too many, a commit that was not made.

Of a server's error the program gets the code and the one-line message. The detail (`Key (email)=(ann@example.com) already exists`), the hint, and the context are left out, because they quote data. A few messages quote a value too, such as `invalid input syntax for type date: "..."`, and a message of the database's own functions says what they say. So treat an `Err` as you treat data: do not show it to strangers as it is.

## Transactions

`db_transaction(name, function)` runs the function in one transaction. There are three ends and no fourth:

- the function returns `Ok`: `COMMIT`;
- it returns `Err`: `ROLLBACK`, and the `Err` is the result;
- the program stops in it, by a diagnostic, a broken contract, `panic`, a limit, or the death of its process: nothing is kept. No code of the program has to run for that. What never sends `COMMIT` is rolled back by the server when the connection closes.

A transaction cannot be left open or forgotten, since only the prelude can begin one, and it ends where the function does.

- **A statement alone is a transaction of its own.** It is committed when its rows were read into the program's type, invariants included. So an `update ... returning` whose rows do not fit keeps nothing.
- **Every transaction is `SERIALIZABLE`.** Transactions that run at the same time have the result they would have had one after the other, so the check `if product.stock < quantity` holds when the update runs. The price is that the database refuses one of two that got in each other's way, with `SQLSTATE 40001`, at any statement or at the commit. This protects against other serializable transactions: a program that writes with a weaker level next to it is not held to it. On a standby, which has no serializable transactions, it is `REPEATABLE READ`; a standby older than PostgreSQL 14 does not say that it is one, and refuses every transaction.
- **Nothing is tried again by itself**, also not after `40001`. Only the caller knows whether what the function did besides (a file, an output) may happen twice. A caller that knows it may says so with `db_retry` (v0.92): `db_retry(20, fn() { db_transaction("shop", fn() { ... }) })` calls the function again after `SQLSTATE 40001` and `40P01`, up to 20 times in all and at least once, and gives any other `Err` back at once. It stands outside of the transaction: inside one, where nothing can go on after a conflict, it gives the conflict to whoever began the transaction. There is no pause between two tries: a transaction that waits for a row another one holds waits at the server. An entry that many clients call at once needs it (`examples/billing`, whose invoice numbers have no gaps). A yes of `require_approval` that was used in a try that was refused is used up, and the next try asks another question, the second one of its run. So ask before the transaction, and look in it whether what the person was shown still holds, as `refund` in `examples/billing` does.
- **An `Err` that nobody looks at does not compile** (`SFR-E0139`, v0.92): `db_execute(...)` as a statement needs its `?`.
- **After a statement failed, the transaction can only be rolled back**, as in PostgreSQL. A function that goes on and returns `Ok` gets an `Err` from `db_transaction` that says so. Pass a failure on with `?`.
- **No transaction inside another** (`SFR-E0127`), also of another database. Functions that change something take part in the transaction of whoever calls them. A statement on another database than the open transaction's is a transaction of its own, and is not taken back with it.
- **A rollback takes back what the database did.** It does not take back an output, a file, or a change to a variable outside of the function.
- **A commit whose answer was lost** is an `Err` that says that nobody knows: `The commit was sent and not answered`. Look before you do it again.

## Limits

- **Time.** Connecting, the look-up of the host's name included, has `--db-seconds` (in the sandbox the names are looked up before the program starts, and have that time for themselves), and so has each statement, by the server's own `statement_timeout`; the client gives up one second later. A transaction as a whole has no limit of its own but the run's (`--hard-wall-seconds`).
- **Memory.** Rows count against `--max-memory` while they arrive, in the interpreter's model, so a query that returns too much stops at the limit and not when the memory is gone. Without that limit a result is at most 256 MiB as values. One row, and any message, is at most 16 MiB, the values of one statement 64 MiB, and they count too.
- **Steps.** A statement costs 1,000 steps and one for each 64 bytes of its text and values; a row costs one and one for each 64 bytes, and its values what they cost elsewhere.
- **The server is not trusted.** Every length it sends is checked before anything is taken by it, and room is taken as bytes arrive, not as they are announced. What does not fit the protocol ends the connection and is an `Err`.

One connection for each database is opened at the first call and kept until the run ends. Under `sarfar serve` every call is a run in a process of its own, so every call opens its own: where that matters, put a pooler that keeps transactions whole on the same machine, such as PgBouncer in transaction mode (which this project has not tested).

## The audit log and the review

With `--audit` every statement has a record, and so has every begin, also one that failed, commit, and rollback ([audit.md](audit.md)): the database's name, the SQL as the program has it, how many values went with it and how many rows came back or were changed, and the SQLSTATE of a refusal. No value, no address, and no user is in it. A commit is in the log before it is sent, so under `--strict`, where a full log stops the program, nothing is committed that the log does not have.

`sarfar check --strict` lists every statement with its place, and each query as a doorway where values enter from outside ([audit.md](audit.md), "The review").

## Tests, calls, servers, and agents

- **`sarfar test`** runs a file that declares a database also without a grant. The tests of rules that take their data as arguments run, and one that reaches the database fails with `SFR-E0126`. So write the rule as a function of its own, `order_total` in the example, and test that. With a grant the test does what it says, on the database that is there, and since v0.92 **all of it is rolled back when the test ends**: see below. There is no fake database.

```console
$ sarfar test examples/warehouse.sfr
running 1 test
test ten of a product cost five percent less ... ok

test result: ok. 1 passed; 0 failed; 0 filtered out
```

**What a test does is rolled back (v0.92).** A test calls the functions of the program, inserts, commits as far as it can tell, and reads what it wrote. When it ends, well or not, nothing of it is in the database, so tests can run again, in any order, on tables that already have rows, and none has to clean up:

```sfr
test "a refused invoice takes no number" {
    first := invoiced()                              // a customer, two products, an invoice
    refused := create_invoice("order-0002", first.head.customer_id, date(2026, 1, 11), [Order(sku: "DESC", quantity: 1)])
    assert_eq(refused, Result.Err(error: "there is no product DESC"))
    next := create_invoice("order-0003", first.head.customer_id, date(2026, 1, 11), [Order(sku: "BOOK", quantity: 1)]).expect("an invoice")
    assert_eq(next.head.number, "INV-2026-00002")
}
```

Each test has a session of its own, and in it one transaction, which begins at the first use of the database and ends with `ROLLBACK`. The transactions of the program are savepoints inside it. So:

- A `db_transaction` that returns `Err`, and a statement that fails, are taken back as in a run, and what comes after them in the test goes on.
- Where a run would commit, the constraints that wait for a commit (`deferrable initially deferred`) are asked, and one that does not hold is the `Err` of the commit, as in a run. What their triggers do is there for the next statement.
- A test has one connection with each database. When it is lost, everything the test did there is gone, so every later use of that database in the test is an `Err`, where a run would connect again.
- **Nothing is ever committed by `sarfar test`**, with any flag. To put rows into a database, run a program.

What is different from a run: the whole test is one transaction, so `now()` stands still, it sees nothing that others commit meanwhile, and a conflict (`40001`) with somebody else stays one however often it is tried again. Tests one after the other do not show what two runs at the same time do to each other: for that, call a service that runs (`crates/sarfar/tests/billing.rs`). A constraint that waits for the commit does not wait, from the second transaction of a test on, when another one in its schema has the same name and cannot wait, or when the user of the grant may not use the schema: then the test refuses more than a run. What PostgreSQL does not roll back stays: the numbers a test takes from a sequence or an `identity` column are gone, so do not compare an `id` with a number; and what a function of the database does elsewhere, over a connection of its own (`dblink`) or in a file, is done. And the rows and keys that a test writes are locked until it ends, so use a database that nobody else is working with.

- **`sarfar call` and `sarfar serve`** take the grants as `run` does. A client of a server can call its entries, and grants nothing.
- **`sarfar mcp`** grants no database: `sarfar_run` and `sarfar_call` refuse a program that declares one, `SFR-E0076`, and the fix names the command for a person to run. An address in a tool call would let an agent choose what this machine connects to. `sarfar_check` checks such a program, and `sarfar_test` tests it as above.

## What it does not protect against

- **The rights of the user in the grant are the outer wall.** `READ ONLY` stops changes; it does not stop a query from reading every table the user may read, and a superuser's `select` reads files of the server. Make a role for the program with the rights it needs.
- **A `select` can call functions**, and a function can do what its owner lets it, such as `pg_notify` or a call to another server through an extension. `READ ONLY` stops what PostgreSQL counts as a change of the database, which those two are not; before PostgreSQL 16, neither is a change of a large object (`lo_create`, `lo_put`).
- **A program can write what it reads** into its output or a file it was granted. Name a column `secret[T]` in the struct where that must not happen ([secrets.md](secrets.md)).
- **`sarfar check` does not know the tables.** A table that does not exist is an `Err` when the statement runs. The checker has no connection, and the same program checks the same everywhere. `sarfar db check` asks the database (v0.91, above), and is right about it only until a table changes.

## For an AI model: the database card

This is the text a model writing SARFAR is given, in the style of the language card.

```text
## PostgreSQL: typed rows, literal SQL, transactions

    @allow(db_write: "shop")          // or @allow(db_read: "shop"), which only reads

    struct Item {
        id: int,
        name: string,
        price: money[EUR],            // from the columns price_amount and price_currency
        due: Option[date]             // NULL only into an Option
    }

    cheap(most: decimal) -> Result[[Item], string] {
        return db_query("shop", "select id, name, price_amount, price_currency, due from items where price_amount <= $1", most)
    }

    rename(id: int, name: string) -> Result[int, string] {
        return db_transaction("shop", fn() -> Result[int, string] {
            n := db_execute("shop", "update items set name = $2 where id = $1", id, name)?
            if n != 1 {
                return Result.Err(error: "no item {id}")      // rolls back
            }
            left: int := db_query_one("shop", "select count(*) from items where name = $1", name)?
            return Result.Ok(value: left)                      // commits
        })
    }

- `db_query` gives `Result[[T], string]`, `db_query_one` `Result[T, string]`, `db_query_optional` `Result[Option[T], string]`, `db_execute` the number of rows changed, `Result[int, string]`. `T` comes from the place: write the type on the binding, or return the call from a function that names it.
- The database's name and the SQL are string literals. No variable, no `+`, no `{...}` in them. Values are `$1`, `$2`, ... in the SQL and follow it as arguments, in order. To choose between two statements write both, in an `if`.
- Fields and columns match one to one by name; use `as` to rename. Cast what is no int, decimal, string, date, bool, or float: `id::text`, `made_at::date`. A `money` field `p` reads `p_amount` and `p_currency`; send one as `amount(m), currency(m)`.
- An error of the server begins with its code: `starts_with(error, "SQLSTATE 23505")` is a duplicate key, `40001` a conflict with another transaction, where the caller may call again. Pass errors on with `?`; after one, the transaction only rolls back.
- A statement longer than a line goes between `"""`, beginning on the next line. Not `+`.
- Many clients at once: `db_retry(20, fn() { db_transaction("shop", fn() { ... }) })`. An `Err` that nothing looks at does not compile: write `?`.
- No transaction inside another. Only select, insert, update, delete, merge, values, table, and with: no `begin`, no `create table`.
- Keep rules in functions that take their data as arguments, and test those: `sarfar test` needs no database for them. Test what sends statements too, `sarfar test FILE --allow-db-write 'shop=...'`: each test is rolled back, so write rows and commit freely, and compare no `id` from a sequence.
- Before the first run, and after every change of a statement or a table: `sarfar db check FILE --allow-db-read 'shop=...' --output json`. It runs nothing and lists every statement that does not fit the database, with a fix, and for each query the struct that takes its rows (`statements[].row`).
```

## What is left out

TLS, and MD5 or plain-text passwords. Every database but PostgreSQL. Migrations and any other change of tables. Arrays as parameters and as columns, and `timestamp`, `uuid`, and `json` as types of their own. Savepoints. Reading a result row by row instead of whole. A pool of connections. A cancel request to a server that does not keep its own timeout. A fake database for tests. A grant for `sarfar mcp`.
