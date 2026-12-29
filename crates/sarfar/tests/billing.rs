//! `examples/billing` (v0.92, `docs/service.md`), a whole service: that its
//! program checks and its rules hold everywhere, and, on a real PostgreSQL,
//! that its statements fit its tables, its tests leave nothing behind, and
//! what clients do at the same time keeps the books right. The second part
//! runs only when `SARFAR_TEST_POSTGRES` names a server, as
//! `scripts/test_databases.sh` starts one; without it each says so and
//! passes. That script also runs every command of the document
//! (`scripts/check_service.py`).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

use serde_json::{json, Value};

use sarfarc::db::wire::Connection;
use sarfarc::db::Databases;

fn billing() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/billing")
}

fn sarfar(args: &[&str]) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_sarfar"));
    command.current_dir(billing()).args(args);
    command
}

/// The exit code, and what was printed on both streams.
fn ended(args: &[&str]) -> (i32, String) {
    let out = sarfar(args).output().unwrap();
    let text = [out.stdout, out.stderr].concat();
    (out.status.code().unwrap(), String::from_utf8(text).unwrap())
}

#[test]
fn the_service_checks_and_its_rules_need_no_database() {
    let (code, out) = ended(&["check", "main.sfr", "--strict"]);
    assert_eq!(code, 0, "{out}");
    // What a reviewer is shown: one file that takes a secret out, and the
    // one that imports it; one step that asks a person; and every statement
    // in one line.
    assert_eq!(out.matches("@allow(reveal)").count(), 2, "{out}");
    assert_eq!(
        out.matches("stops for a person's approval").count(),
        1,
        "{out}"
    );
    assert!(
        out.contains("in find_unpaid: select b.number, c.name as customer, c.email, b.due, b.open_amount, b.open_currency from balances as b join customers as c on c.id = b.customer_id where b.due < $1"),
        "{out}"
    );
    let (code, out) = ended(&["test", "rules.sfr"]);
    assert_eq!(code, 0, "{out}");
    let (code, out) = ended(&["test", "tests.sfr", "--filter", "small refund"]);
    assert_eq!(code, 1);
    assert!(
        out.contains("SFR-E0126") && out.contains("--allow-db-write books="),
        "{out}"
    );
}

/// A database of this test's own with the tables and the rights, and the
/// grant of it to `clerk`.
struct Books {
    name: String,
    dir: String,
    port: u16,
}

fn books(name: &str) -> Option<Books> {
    let Ok(place) = std::env::var("SARFAR_TEST_POSTGRES") else {
        eprintln!("not run: SARFAR_TEST_POSTGRES names no server (scripts/test_databases.sh)");
        return None;
    };
    let (dir, port) = place.rsplit_once(':').expect("DIR:PORT");
    let books = Books {
        name: format!("billing_{name}"),
        dir: dir.to_string(),
        port: port.parse().unwrap(),
    };
    let make = [
        format!("drop database if exists {}", books.name),
        format!("create database {}", books.name),
        // Several tests make it, at the same time.
        "do $$ begin create role billing_clerk login; exception when others then null; end $$"
            .to_string(),
    ];
    books.admin("postgres", &make);
    let read = |file: &str| std::fs::read_to_string(billing().join(file)).unwrap();
    books.admin(
        &books.name,
        &[
            read("schema.sql"),
            read("rights.sql").replace("to clerk", "to billing_clerk"),
        ],
    );
    Some(books)
}

impl Books {
    fn admin(&self, database: &str, statements: &[String]) {
        let mut all = Databases::default();
        let grant = format!(
            "x=postgres://postgres@:{}/{database}?host={}",
            self.port, self.dir
        );
        all.grant("", &grant, true).unwrap();
        let mut session = Connection::open(&all.granted[0], &all).unwrap();
        for sql in statements {
            session.allow(all.time());
            session
                .simple(sql)
                .unwrap_or_else(|why| panic!("{sql}: {why:?}"));
        }
        session.close();
    }

    fn grant(&self) -> String {
        format!(
            "--allow-db-write=books=postgres://billing_clerk@:{}/{}?host={}",
            self.port, self.name, self.dir
        )
    }

    /// What one query gives, asked by a program of its own.
    fn count(&self, sql: &str) -> i64 {
        let file =
            std::env::temp_dir().join(format!("sarfar-{}-{}.sfr", self.name, std::process::id()));
        std::fs::write(&file, format!("@allow(db_write: \"books\")\n\nmain {{\n    n: Result[int, string] := db_query_one(\"books\", \"{sql}\")\n    echo(n.expect(\"a number\"))\n}}\n")).unwrap();
        let (code, out) = ended(&["run", file.to_str().unwrap(), &self.grant()]);
        std::fs::remove_file(&file).unwrap();
        assert_eq!(code, 0, "{out}");
        out.trim().parse().unwrap()
    }

    fn serve(&self) -> Service {
        let mut child = sarfar(&[
            "serve",
            "main.sfr",
            "--strict",
            "--listen",
            "127.0.0.1:0",
            &self.grant(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
        let mut log = BufReader::new(child.stderr.take().unwrap());
        let mut line = String::new();
        let port = loop {
            line.clear();
            assert_ne!(log.read_line(&mut line).unwrap(), 0, "it did not start");
            if let Some((_, port)) = line.trim().split_once("listening on http://127.0.0.1:") {
                break port.parse().unwrap();
            }
        };
        // Somebody has to read the log, or the server waits.
        std::thread::spawn(move || std::io::copy(&mut log, &mut std::io::sink()));
        Service { child, port }
    }
}

struct Service {
    child: Child,
    port: u16,
}

impl Drop for Service {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Service {
    /// Call an entry, and give the value inside `Ok`, or the text of an `Err`.
    fn call(&self, entry: &str, arguments: Value) -> Result<Value, String> {
        let body = arguments.to_string();
        let mut stream = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        write!(
            stream,
            "POST /call/{entry} HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        let report: Value = serde_json::from_str(answer.split_once("\r\n\r\n").unwrap().1).unwrap();
        let result = &report["result"];
        match (&result["Ok"]["value"], &result["Err"]["error"]) {
            (Value::Null, Value::String(why)) => Err(why.clone()),
            (Value::Null, _) => panic!("{entry}: {answer}"),
            (value, _) => Ok(value.clone()),
        }
    }
}

fn euros(amount: &str) -> Value {
    json!({"amount": amount, "currency": "EUR"})
}

#[test]
fn the_statements_fit_and_the_tests_leave_nothing() {
    let Some(books) = books("tests") else { return };
    let (code, out) = ended(&["db", "check", "main.sfr", &books.grant()]);
    assert_eq!((code, out.contains("25 fit\n")), (0, true), "{out}");
    let rows = "select (select count(*) from customers) + (select count(*) from requests) + (select count(*) from number_ranges)";
    for _ in 0..2 {
        let (code, out) = ended(&["test", "tests.sfr", &books.grant()]);
        assert_eq!(
            (code, out.contains(" 19 passed; 0 failed")),
            (0, true),
            "{out}"
        );
        assert_eq!(books.count(rows), 0);
    }
}

/// Twenty invoices, each asked for twice, and all of it at the same time.
#[test]
fn clients_at_the_same_time_make_each_invoice_once_and_no_gap() {
    let Some(books) = books("numbers") else {
        return;
    };
    let service = books.serve();
    let customer = service
        .call(
            "add_customer",
            json!({"name": "A", "email": "a@example.com", "payment_days": 14}),
        )
        .unwrap();
    service
        .call("add_product", json!({"product": {"sku": "PEN", "name": "Pen", "price": euros("0.50"), "tax_rate": "0.19"}}))
        .unwrap();
    let order = |n: usize| {
        json!({"key": format!("order-{n:04}"), "customer_id": customer["id"], "issued": "2026-05-01",
               "order": [{"sku": "PEN", "quantity": n + 1}]})
    };
    let made: Vec<(usize, Value)> = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..40)
            .map(|n| {
                let (service, order) = (&service, order(n / 2));
                scope.spawn(move || (n / 2, service.call("create_invoice", order).unwrap()))
            })
            .collect();
        calls.into_iter().map(|call| call.join().unwrap()).collect()
    });
    let mut numbers = vec![Value::Null; 20];
    for (n, invoice) in &made {
        // Each client got the invoice of its order, and the two that asked
        // for the same got the same.
        assert_eq!(invoice["lines"][0]["quantity"], json!(n + 1));
        let number = &invoice["head"]["number"];
        assert!(numbers[*n].is_null() || numbers[*n] == *number, "{made:?}");
        numbers[*n] = number.clone();
    }
    let mut numbers: Vec<&str> = numbers.iter().map(|n| n.as_str().unwrap()).collect();
    numbers.sort();
    let expected: Vec<String> = (1..=20).map(|n| format!("INV-2026-{n:05}")).collect();
    assert_eq!(numbers, expected);
    assert_eq!(books.count("select count(*) from invoices"), 20);
}

/// Ten payments of 40 euros on an invoice of 119: two fit.
#[test]
fn payments_at_the_same_time_never_pay_too_much() {
    let Some(books) = books("payments") else {
        return;
    };
    let service = books.serve();
    let customer = service
        .call(
            "add_customer",
            json!({"name": "A", "email": "a@example.com", "payment_days": 14}),
        )
        .unwrap();
    service
        .call("add_product", json!({"product": {"sku": "BOX", "name": "Box", "price": euros("100.00"), "tax_rate": "0.19"}}))
        .unwrap();
    let invoice = service
        .call("create_invoice", json!({"key": "order-0001", "customer_id": customer["id"], "issued": "2026-05-01", "order": [{"sku": "BOX", "quantity": 1}]}))
        .unwrap();
    let number = &invoice["head"]["number"];
    let paid: Vec<Result<Value, String>> = std::thread::scope(|scope| {
        let calls: Vec<_> = (0..10)
            .map(|n| {
                let service = &service;
                let payment = json!({"key": format!("payment-{n}"), "payment": {"invoice": number, "received": "2026-05-02", "amount": euros("40.00"), "reference": "x"}});
                scope.spawn(move || service.call("record_payment", payment))
            })
            .collect();
        calls.into_iter().map(|call| call.join().unwrap()).collect()
    });
    assert_eq!(paid.iter().filter(|p| p.is_ok()).count(), 2, "{paid:?}");
    for refused in paid.iter().filter_map(|p| p.as_ref().err()) {
        assert_eq!(
            refused,
            "EUR 40.00 is more than the EUR 39.00 that are open on INV-2026-00001"
        );
    }
    assert_eq!(books.count("select sum(amount)::bigint from payments"), 80);
}

/// An invoice of 1000 euros without tax, for a customer with an account.
fn one_invoice(service: &Service) -> Value {
    let customer = service
        .call(
            "add_customer",
            json!({"name": "A", "email": "a@example.com", "payment_days": 14}),
        )
        .unwrap();
    service
        .call(
            "set_account",
            json!({"customer_id": customer["id"], "iban": "DE02120300000000202051"}),
        )
        .unwrap();
    service
        .call("add_product", json!({"product": {"sku": "BOX", "name": "Box", "price": euros("1000.00"), "tax_rate": "0"}}))
        .unwrap();
    service
        .call("create_invoice", json!({"key": "order-0001", "customer_id": customer["id"], "issued": "2026-05-01", "order": [{"sku": "BOX", "quantity": 1}]}))
        .unwrap()
}

/// A yes is for the account that was shown, also when another one ends with
/// the same digits; and it is still there for the transaction that has to be
/// done again because of another one.
#[test]
fn a_yes_is_for_one_account_and_outlives_a_conflict() {
    let Some(books) = books("refunds") else {
        return;
    };
    let service = books.serve();
    let number = &one_invoice(&service)["head"]["number"];
    service
        .call("record_payment", json!({"key": "payment-1", "payment": {"invoice": number, "received": "2026-05-02", "amount": euros("1000.00"), "reference": "x"}}))
        .unwrap();
    service
        .call("credit_invoice", json!({"key": "credit-01", "number": number, "issued": "2026-05-03", "reason": "x", "items": [{"position": 1, "quantity": 1}]}))
        .unwrap();
    // The first refund that is written meets another transaction.
    books.admin(
        &books.name,
        &[
            "create sequence tries".to_string(),
            "grant all on tries to billing_clerk".to_string(),
            "create function clash() returns trigger language plpgsql as $$ begin if nextval('tries') = 1 then raise exception 'clash' using errcode = '40001'; end if; return new; end $$".to_string(),
            "create trigger clash before insert on refunds for each row execute function clash()".to_string(),
        ],
    );
    let dir = std::env::temp_dir().join(format!("sarfar-billing-yes-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("asked")).unwrap();
    std::fs::write(dir.join("key"), [7u8; 32]).unwrap();
    let place = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let (asked, key) = (place("asked"), place("key"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&key, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    let arguments = json!({"key": "refund-01", "number": number, "paid_on": "2026-05-04", "back": euros("1000.00")}).to_string();
    let refund = || {
        ended(&[
            "call",
            "main.sfr",
            "refund",
            "--args",
            &arguments,
            &books.grant(),
            "--approvals",
            &asked,
            "--approval-key-file",
            &key,
        ])
        .1
    };
    let say_yes = || {
        for file in std::fs::read_dir(&asked).unwrap() {
            let file = file.unwrap().path();
            let file = file.to_str().unwrap();
            if file.ends_with(".request.json") {
                let (code, out) =
                    ended(&["approve", file, "--key-file", &key, "--by", "ann", "--yes"]);
                assert_eq!(code, 0, "{out}");
            }
        }
    };
    let out = refund();
    assert!(out.contains("account ****2051 (version 1)"), "{out}");
    say_yes();
    // Another account with the same end: the yes was not for this one.
    service
        .call(
            "set_account",
            json!({"customer_id": 1, "iban": "FR7630006000011234562051"}),
        )
        .unwrap();
    let out = refund();
    assert!(
        out.contains("account ****2051 (version 2)") && out.contains("nobody has approved it yet"),
        "{out}"
    );
    assert_eq!(books.count("select count(*) from refunds"), 0);
    say_yes();
    // One call is enough, though its first transaction is refused.
    let out = refund();
    assert!(
        out.contains("\"refunded\":{\"amount\":\"1000.00\""),
        "{out}"
    );
    assert_eq!(
        books.count("select count(*) from refunds where iban = 'FR7630006000011234562051'"),
        1
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

/// The rights of the service's user hold whatever a program tries.
#[test]
fn no_program_changes_an_invoice() {
    let Some(books) = books("rights") else { return };
    let service = books.serve();
    let number = &one_invoice(&service)["head"]["number"];
    let file =
        std::env::temp_dir().join(format!("sarfar-billing-rights-{}.sfr", std::process::id()));
    std::fs::write(
        &file,
        "@allow(db_write: \"books\")\n\nmain {\n    echo(db_execute(\"books\", \"update invoices set net_amount = 1\"))\n    echo(db_execute(\"books\", \"delete from payments\"))\n    echo(db_execute(\"books\", \"update number_ranges set last = 1 where series = 'none'\"))\n    echo(db_execute(\"books\", \"insert into invoice_lines select invoice, 2, sku, description, 1, 0.01, 0, 0.01, 0 from invoice_lines\"))\n    echo(db_execute(\"books\", \"insert into invoices select 'INV-X', customer_id, issued, due, net_amount, tax_amount, gross_amount from invoices\"))\n}\n",
    )
    .unwrap();
    let (code, out) = ended(&["run", file.to_str().unwrap(), &books.grant()]);
    std::fs::remove_file(&file).unwrap();
    assert_eq!(code, 0, "{out}");
    let lines: Vec<&str> = out.lines().collect();
    assert!(lines[0].contains("SQLSTATE 42501"), "{out}");
    assert!(lines[1].contains("SQLSTATE 42501"), "{out}");
    assert_eq!(lines[2], "Result.Ok(value: 0)");
    // What it may add is no change of what is there: a line more, or an
    // invoice without lines, does not add up.
    for (line, number) in [(lines[3], number.as_str().unwrap()), (lines[4], "INV-X")] {
        let wanted = format!("SQLSTATE 23514: the lines of {number} do not add up to it");
        assert!(line.contains(&wanted), "{out}");
    }
}
