//! Approvals by a person (`docs/approvals.md`): a run goes past
//! `require_approval` only with a yes to exactly what it asks, once, and every
//! way around that which we could think of ends at the same stop.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use sarfarc::approvals::{
    answer_name, digest_of, now, request_name, visible, Answer, ApprovalKey, Approvals, Request,
    Store, Verdict,
};
use sarfarc::entry::{CallReport, CallStatus};
use sarfarc::{
    call_source_with, check_source, check_source_with, render_human, run_source_with, test_source,
    Access, AuditOptions, AuditTo, Report, RunOptions,
};

#[path = "support/pg.rs"]
mod pg;

const PAY: &str = r#"@entry
pay(vendor: string, cents: int) -> string {
    require_approval("Pay {cents} cents to {vendor}?")
    return "paid {vendor}"
}
"#;
const ARGS: &str = r#"{"vendor": "Ann", "cents": 500}"#;
const HOUR: u64 = 3600;

/// A directory of approvals and its key, removed at the end.
struct Desk {
    dir: PathBuf,
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Desk {
    fn new() -> Desk {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sarfar-approve-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("asked")).unwrap();
        // A key of its own, so that no test's program holds another's.
        let key = format!("{:>64}", format!("key {} {n}", std::process::id()));
        std::fs::write(dir.join("key"), key).unwrap();
        Desk { dir }
    }

    fn key(&self) -> ApprovalKey {
        ApprovalKey::read(&self.dir.join("key")).unwrap()
    }

    fn asked(&self) -> PathBuf {
        self.dir.join("asked")
    }

    fn options(&self) -> RunOptions {
        RunOptions {
            approvals: Approvals::from(Some(Store::open(&self.asked(), self.key()).unwrap())),
            audit: Some(AuditOptions {
                to: AuditTo::Report,
                max_records: 1000,
                max_bytes: 1 << 20,
            }),
            ..RunOptions::default()
        }
    }

    fn call(&self, source: &str, args: &str) -> CallReport {
        call_source_with("pay.sfr", source, "pay", args, &self.options(), false)
    }

    fn run(&self, source: &str) -> Report {
        run_source_with("pay.sfr", source, &self.options())
    }

    /// Answer as `sarfar approve` does, with another time or another key.
    fn answer(&self, digest: &str, verdict: Verdict, at: u64, valid: u64, key: &ApprovalKey) {
        let answer = Answer::new(digest, verdict, "ann", None, at, valid, key);
        self.put(digest, &answer.to_text());
    }

    fn put(&self, digest: &str, text: &str) {
        std::fs::write(self.asked().join(answer_name(digest)), text).unwrap();
    }

    fn approve(&self, digest: &str) {
        // Two answers in one millisecond would be one.
        std::thread::sleep(std::time::Duration::from_millis(2));
        self.answer(digest, Verdict::Approved, now(), HOUR, &self.key());
    }
}

fn digest(report: &CallReport) -> String {
    assert_eq!(report.status, CallStatus::NeedsApproval, "{report:?}");
    assert_eq!(report.exit_code(), 7);
    report.approval.as_ref().unwrap().digest.clone()
}

fn digest_of_run(report: &Report) -> String {
    assert_eq!(report.diagnostics[0].id, "SFR-E0128", "{report:?}");
    assert_eq!(sarfarc::report_exit_code(report), 7);
    report.approval.as_ref().unwrap().digest.clone()
}

/// The actions of the log's approvals, with who answered.
fn log(records: &[sarfarc::chain::ChainedRecord]) -> Vec<String> {
    records
        .iter()
        .map(|record| serde_json::to_value(record).unwrap())
        .filter(|json| json["record"] == "approval")
        .map(|json| {
            format!(
                "{} {}",
                json["action"].as_str().unwrap(),
                json["by"].as_str().unwrap_or("-")
            )
        })
        .collect()
}

#[test]
fn a_call_goes_on_after_a_yes_and_only_once() {
    let desk = Desk::new();
    let first = desk.call(PAY, ARGS);
    let asked = digest(&first);
    assert_eq!(first.result, None);
    assert_eq!(log(&first.audit), ["requested -"]);
    // The file, the report, and the digest are of the same text.
    let request = first.approval.clone().unwrap().request.unwrap();
    assert_eq!(digest_of(&request), asked);
    let file = std::fs::read_to_string(desk.asked().join(request_name(&asked))).unwrap();
    assert_eq!(file, format!("{request}\n"));
    assert_eq!(Request::read(&file).unwrap().digest(), asked);
    // Asking again asks the same.
    assert_eq!(digest(&desk.call(PAY, ARGS)), asked);

    desk.approve(&asked);
    let second = desk.call(PAY, ARGS);
    assert_eq!(second.status, CallStatus::Returned, "{second:?}");
    assert_eq!(second.result.as_deref(), Some("\"paid Ann\""));
    assert_eq!(log(&second.audit), ["approved ann"]);

    let third = desk.call(PAY, ARGS);
    assert_eq!(digest(&third), asked);
    assert!(
        third.diagnostics[0].message.contains("a run has used it"),
        "{third:?}"
    );
    assert_eq!(log(&third.audit), ["used ann"]);
    // Also when the answer's file is put back, and after the next yes.
    desk.approve(&asked);
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::Returned);
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::NeedsApproval);
}

#[test]
fn of_many_runs_at_once_one_goes_on() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    desk.approve(&asked);
    let through = std::thread::scope(|scope| {
        let runs: Vec<_> = (0..8)
            .map(|_| scope.spawn(|| desk.call(PAY, ARGS).ok))
            .collect();
        runs.into_iter()
            .map(|run| run.join().unwrap())
            .filter(|ok| *ok)
            .count()
    });
    assert_eq!(through, 1);
}

#[test]
fn a_yes_is_for_one_text_one_program_and_one_set_of_arguments() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    desk.approve(&asked);
    // Other arguments, also ones the text does not show.
    let more = PAY.replace("cents: int)", "cents: int, note: Option[string])");
    let hidden = r#"{"vendor": "Ann", "cents": 500, "note": "x"}"#;
    let plain = digest(&desk.call(&more, ARGS));
    assert_ne!(digest(&desk.call(&more, hidden)), plain);
    for (source, args) in [
        (PAY.to_string(), r#"{"vendor": "Bob", "cents": 500}"#),
        (PAY.to_string(), r#"{"vendor": "Ann", "cents": 501}"#),
        // The same values, spelled otherwise: another start of the program.
        (PAY.to_string(), r#"{"cents": 500, "vendor": "Ann"}"#),
        // Another program, though it asks the same and differs in a comment.
        (format!("{PAY}// more\n"), ARGS),
        (PAY.replace("\"paid ", "\"PAID "), ARGS),
        (PAY.replace("Pay {cents}", "Send {cents}"), ARGS),
    ] {
        let other = digest(&desk.call(&source, args));
        assert_ne!(other, asked, "{source} {args}");
        // Nor does the yes count under the other's name.
        let yes = std::fs::read_to_string(desk.asked().join(answer_name(&asked))).unwrap();
        desk.put(&other, &yes);
        let report = desk.call(&source, args);
        assert_eq!(report.status, CallStatus::NeedsApproval);
        assert!(report.diagnostics[0]
            .message
            .contains("it answers another request"));
        assert_eq!(log(&report.audit), ["invalid -"]);
    }
    // None of that used it.
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::Returned);
}

#[test]
fn an_answer_that_was_changed_or_made_with_another_key_is_none() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    let good = Answer::new(
        &asked,
        Verdict::Approved,
        "ann",
        None,
        now(),
        HOUR,
        &desk.key(),
    );
    let good = good.to_text();
    let refused = |text: &str, says: &str| {
        desk.put(&asked, text);
        let report = desk.call(PAY, ARGS);
        assert_eq!(report.status, CallStatus::NeedsApproval, "{text}");
        assert!(report.diagnostics[0].message.contains(says), "{report:?}");
    };
    let json: serde_json::Value = serde_json::from_str(&good).unwrap();
    let field = |name: &str| json[name].as_str().unwrap().to_string();
    let changed = "or was changed since";
    refused(&good.replace("\"ann\"", "\"eve\""), changed);
    refused(
        &good.replace(&field("until"), "2999-01-01T00:00:00.000Z"),
        changed,
    );
    refused(
        &good.replace(&field("at"), "2020-01-01T00:00:00.000Z"),
        changed,
    );
    refused(&good.replace(&field("mac"), &"0".repeat(64)), changed);
    refused(&good.replace(&field("mac"), ""), changed);
    refused(
        &good.replace(&field("mac"), &field("mac").to_uppercase()),
        changed,
    );
    refused(
        &good.replace("\"reason\":null", "\"reason\":\"x\""),
        changed,
    );
    let no = Answer::new(
        &asked,
        Verdict::Denied,
        "ann",
        None,
        now(),
        HOUR,
        &desk.key(),
    );
    refused(&no.to_text().replace("denied", "approved"), changed);
    // The key of somebody else.
    let other = desk.dir.join("other");
    std::fs::write(&other, "x".repeat(40)).unwrap();
    let other = ApprovalKey::read(&other).unwrap();
    let forged = Answer::new(&asked, Verdict::Approved, "ann", None, now(), HOUR, &other);
    refused(&forged.to_text(), changed);
    // What is no answer at all.
    for text in [
        "",
        "{}",
        "yes",
        "[]",
        &good.replace("{\"approval\"", "{\"also\":1,\"approval\""),
    ] {
        refused(text, "it is not an answer");
    }
    refused(&format!("{good}{good}"), "it is not an answer");
    std::fs::remove_file(desk.asked().join(answer_name(&asked))).unwrap();
    std::fs::create_dir(desk.asked().join(answer_name(&asked))).unwrap();
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::NeedsApproval);
    std::fs::remove_dir(desk.asked().join(answer_name(&asked))).unwrap();
    // White space is no change, and the untouched one counts.
    desk.put(&asked, &good.replace(",\"", ", \""));
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::Returned);
    // And is used up, however it is spelled.
    refused(&good, "a run has used it");
}

#[test]
fn the_time_of_an_answer_is_kept() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    let key = desk.key();
    desk.answer(
        &asked,
        Verdict::Approved,
        now() - 2 * HOUR * 1000,
        HOUR,
        &key,
    );
    let report = desk.call(PAY, ARGS);
    assert_eq!(report.status, CallStatus::NeedsApproval);
    assert!(
        report.diagnostics[0].message.contains("held until"),
        "{report:?}"
    );
    assert_eq!(log(&report.audit), ["expired ann"]);
    // From a clock that is far ahead, or from no time at all.
    desk.answer(&asked, Verdict::Approved, now() + HOUR * 1000, HOUR, &key);
    let report = desk.call(PAY, ARGS);
    assert!(
        report.diagnostics[0].message.contains("clock"),
        "{report:?}"
    );
    desk.answer(&asked, Verdict::Approved, u64::MAX, HOUR, &key);
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::NeedsApproval);
    // A minute ahead is what clocks do.
    desk.answer(&asked, Verdict::Approved, now() + 60_000, HOUR, &key);
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::Returned);
    // A no ends too, and then it is asked again.
    desk.answer(&asked, Verdict::Denied, now() - 2 * HOUR * 1000, HOUR, &key);
    let report = desk.call(PAY, ARGS);
    assert_eq!(report.status, CallStatus::NeedsApproval);
    assert!(
        report.diagnostics[0].message.contains("the no of \"ann\""),
        "{report:?}"
    );
}

#[test]
fn a_no_stops_the_run_and_stays() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    let no = Answer::new(
        &asked,
        Verdict::Denied,
        "ann",
        Some("wrong vendor"),
        now(),
        HOUR,
        &desk.key(),
    );
    desk.put(&asked, &no.to_text());
    for _ in 0..2 {
        let report = desk.call(PAY, ARGS);
        assert_eq!(report.status, CallStatus::Denied);
        assert_eq!(report.exit_code(), 8);
        assert_eq!(report.diagnostics[0].id, "SFR-E0129");
        let message = &report.diagnostics[0].message;
        assert!(
            message.contains("wrong vendor") && message.contains("\"ann\""),
            "{message}"
        );
        assert_eq!(log(&report.audit), ["denied ann"]);
    }
    // The person may think again.
    desk.approve(&asked);
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::Returned);
}

#[test]
fn without_a_store_no_run_goes_past() {
    let report = call_source_with("pay.sfr", PAY, "pay", ARGS, &RunOptions::default(), false);
    assert_eq!(report.status, CallStatus::NeedsApproval);
    assert!(report.diagnostics[0]
        .suggested_fix
        .as_ref()
        .unwrap()
        .contains("--approvals DIR"));
    // The request is that of a run with one: it can be answered ahead.
    let desk = Desk::new();
    desk.approve(&report.approval.unwrap().digest);
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::Returned);
}

#[test]
fn a_run_binds_its_arguments_and_stops_where_it_is() {
    let desk = Desk::new();
    let source = "main {\n    who := \"Ann\"\n    echo(\"before\")\n    require_approval(\"Delete the files of {who}?\")\n    echo(\"after\")\n}\n";
    let first = desk.run(source);
    assert_eq!(first.stdout, "before\n");
    let asked = digest_of_run(&first);
    let mut options = desk.options();
    options.args = vec!["--force".to_string()];
    let other = run_source_with("pay.sfr", source, &options);
    assert_ne!(digest_of_run(&other), asked);
    desk.approve(&asked);
    let second = desk.run(source);
    assert!(second.ok, "{second:?}");
    assert_eq!(second.stdout, "before\nafter\n");
}

#[test]
fn each_question_of_a_run_needs_its_own_yes() {
    let desk = Desk::new();
    // The same words twice are two questions.
    let source = "main {\n    for i in 0..2 {\n        who := \"Ann\"\n        require_approval(\"Pay {who}?\")\n        echo(i)\n    }\n}\n";
    let first = digest_of_run(&desk.run(source));
    desk.approve(&first);
    let report = desk.run(source);
    assert_eq!(report.stdout, "0\n");
    let second = digest_of_run(&report);
    assert_ne!(second, first);
    assert!(
        report.diagnostics[0]
            .message
            .contains("1 approval was used up"),
        "{report:?}"
    );
    assert_eq!(log(&report.audit), ["approved ann", "requested -"]);
    // A run that is started again does the first step again, so it needs a
    // new yes for it.
    desk.approve(&second);
    assert_eq!(digest_of_run(&desk.run(source)), first);
    desk.approve(&first);
    let last = desk.run(source);
    assert_eq!(last.stdout, "0\n1\n");
    assert_eq!(log(&last.audit), ["approved ann", "approved ann"]);
}

#[test]
fn a_file_written_before_the_question_is_counted_in_the_message() {
    let desk = Desk::new();
    let source = "main {\n    r := write_file(\"a.txt\", \"x\")\n    echo(r.is_ok())\n    require_approval(\"Go on?\")\n}\n";
    let mut options = desk.options();
    options.write = Access::Everywhere;
    options.files_dir = Some(desk.dir.clone());
    let report = run_source_with("pay.sfr", source, &options);
    assert!(
        report.diagnostics[0].message.contains("1 file was written"),
        "{report:?}"
    );
}

#[test]
fn no_program_reaches_the_key_or_the_directory() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    desk.approve(&asked);
    let key = desk.dir.join("key");
    std::fs::copy(&key, desk.dir.join("copy")).unwrap();
    let answer = desk.asked().join(answer_name(&asked));
    let text = |path: &Path| format!("{:?}", path.to_str().unwrap());
    let mut options = desk.options();
    options.read = Access::Everywhere;
    options.write = Access::Everywhere;
    for (code, says) in [
        (
            format!("read_file({})", text(&key)),
            "holds the key that approvals are made with",
        ),
        (
            format!("read_file({})", text(&desk.dir.join("copy"))),
            "holds the key",
        ),
        (
            format!("read_file({})", text(&answer)),
            "is in the directory of approvals",
        ),
        (
            format!("write_file({}, \"\")", text(&answer)),
            "is in the directory of approvals",
        ),
        (
            format!("write_file({}, \"\")", text(&desk.asked().join("new"))),
            "is in the directory of approvals",
        ),
        (
            format!(
                "write_file({}, \"\")",
                text(&desk.dir.join("asked/../asked/new"))
            ),
            "is in the directory of approvals",
        ),
        (format!("write_file({}, \"\")", text(&key)), "holds the key"),
    ] {
        let source = format!("main {{\n    r := {code}\n    echo(r)\n}}\n");
        let report = run_source_with("pay.sfr", &source, &options);
        assert!(report.stdout.contains(says), "{code}: {report:?}");
    }
    // Nor does an audit log go over one of them, or among them.
    std::fs::create_dir(desk.dir.join("other")).unwrap();
    let new = desk.dir.join("other/../asked/log");
    for file in [&key, &answer, &new] {
        options.audit = Some(AuditOptions {
            to: AuditTo::File(file.clone()),
            max_records: 10,
            max_bytes: 1000,
        });
        let before = std::fs::read(file).ok();
        let report = run_source_with("pay.sfr", "main {\n    echo(1)\n}\n", &options);
        assert_eq!(report.diagnostics[0].id, "SFR-E0024", "{report:?}");
        assert_eq!(std::fs::read(file).ok(), before);
    }
}

#[test]
fn a_directory_that_takes_nothing_lets_nobody_through() {
    let desk = Desk::new();
    let options = desk.options();
    let asked = digest(&desk.call(PAY, ARGS));
    // The mark of a use cannot be made: something else is there.
    desk.approve(&asked);
    let answer = std::fs::read_to_string(desk.asked().join(answer_name(&asked))).unwrap();
    let mac = serde_json::from_str::<serde_json::Value>(&answer).unwrap()["mac"]
        .as_str()
        .unwrap()
        .to_string();
    std::fs::create_dir(desk.asked().join(format!("{mac}.used"))).unwrap();
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::NeedsApproval);
    // The directory is gone.
    std::fs::remove_dir_all(desk.asked()).unwrap();
    let report = call_source_with("pay.sfr", PAY, "pay", ARGS, &options, false);
    assert_eq!(report.status, CallStatus::NeedsApproval);
    assert!(
        report.diagnostics[0]
            .suggested_fix
            .as_ref()
            .unwrap()
            .contains("takes no file"),
        "{report:?}"
    );
}

#[test]
fn a_transaction_that_waits_for_a_person_is_rolled_back() {
    let server = pg::server(|_, _| pg::Reply::Done("DELETE 3"));
    let desk = Desk::new();
    let source = r#"@allow(db_write: "shop")

main {
    r := db_transaction("shop", fn() -> Result[int, string] {
        n := db_execute("shop", "delete from orders where year < $1", 2020)?
        require_approval("Delete {n} orders?")
        return Result.Ok(value: n)
    })
    echo(r)
}
"#;
    let run = || {
        let mut options = desk.options();
        options.databases.seconds = Some(10);
        options
            .databases
            .grant("--allow-db-write", &server.grant(), true)
            .unwrap();
        run_source_with("pay.sfr", source, &options)
    };
    let first = run();
    let asked = digest_of_run(&first);
    assert_eq!(first.stdout, "");
    server.log_with("closed");
    assert!(!server.log().iter().any(|line| line.starts_with("commit")));
    desk.approve(&asked);
    let second = run();
    assert_eq!(second.stdout, "Result.Ok(value: 3)\n", "{second:?}");
    assert!(server.log().iter().any(|line| line.starts_with("commit")));
    // Approved is in the log before the commit is.
    let kinds: Vec<String> = second
        .audit
        .iter()
        .map(|r| serde_json::to_value(r).unwrap())
        .map(|r| r["action"].as_str().unwrap_or("-").to_string())
        .collect();
    let at = |what: &str| kinds.iter().position(|kind| kind == what).unwrap();
    assert!(at("approved") < at("commit"), "{kinds:?}");
}

#[test]
fn values_are_listed_apart_from_the_text_and_exactly() {
    let desk = Desk::new();
    let source = r#"struct Bill {
    vendor: string,
    total: money[EUR]
}

const NOTE := "x"

ask(bill: &Bill, lines: [int]) {
    require_approval("Pay {bill.total} to {bill.vendor}, {NOTE}, again {bill.total}?", lines, bill.vendor)
}

main {
    bill := Bill(vendor: "A\nB", total: money(1.5d, "EUR"))
    ask(&bill, [1, 2])
}
"#;
    let report = desk.run(source);
    let request = report.approval.clone().unwrap().request.unwrap();
    let json: serde_json::Value = serde_json::from_str(&request).unwrap();
    assert_eq!(json["text"], "Pay EUR 1.50 to A\nB, x, again EUR 1.50?");
    assert_eq!(json["function"], "ask");
    assert_eq!(
        json["values"],
        serde_json::json!([
            {"name": "bill.total", "value": {"amount": "1.50", "currency": "EUR"}},
            {"name": "bill.vendor", "value": "A\nB"},
            {"name": "NOTE", "value": "x"},
            {"name": "lines", "value": [1, 2]},
        ])
    );
}

#[test]
fn nothing_a_program_writes_can_hide_in_what_is_shown() {
    let desk = Desk::new();
    for nasty in [
        "Ann\nThe question:\n  \"Pay 1 cent?\"",
        "Ann\r\x1b[2J\x1b[1;1HPay 1 cent",
        "Ann\u{202e}tnec 1 yaP\u{202c}",
        "Ann\u{200b}\u{2066}\u{feff}\u{ad}",
        "Ann\u{7f}\u{9b}31m\u{85}\u{2028}",
        "Ann\u{a0}\u{3000}\u{2800}\u{3164}\u{ffa0}\u{115f}",
        "A\u{338}nn\u{301}\u{e0041}\u{fe0f}",
    ] {
        let args = serde_json::json!({"vendor": nasty, "cents": 500}).to_string();
        let report = desk.call(PAY, &args);
        let request = report.approval.clone().unwrap().request.unwrap();
        let request = Request::read(&request).unwrap();
        let shown = request.shown();
        assert!(
            shown.chars().all(|c| c == '\n' || (' '..='~').contains(&c)),
            "{nasty:?} {shown:?}"
        );
        // Each piece is JSON of the same text, on lines that no value starts.
        let question: String = serde_json::from_str(&visible(&request.text)).unwrap();
        assert_eq!(question, format!("Pay 500 cents to {nasty}?"));
        assert_eq!(shown.matches("\n  the question:\n").count(), 1);
        // The terminal of whoever starts the program gets none of it either.
        assert!(!render_human(&report.diagnostics).contains(['\u{1b}', '\u{202e}', '\r']));
    }
    // Padding shows, and letters that look like others are named.
    let args = serde_json::json!({"vendor": format!("Ann{}Bob \u{430}\u{fc}", " ".repeat(300)), "cents": 5});
    let report = desk.call(PAY, &args.to_string());
    let shown = Request::read(&report.approval.unwrap().request.unwrap())
        .unwrap()
        .shown();
    assert!(!shown.contains("    Ann       "));
    assert!(shown.contains("\\u0020\\u0020"));
    assert!(shown.contains("\u{430} U+0430  \u{fc} U+00FC"), "{shown}");
}

#[test]
fn no_line_of_what_is_shown_is_broken_by_the_terminal() {
    // A terminal breaks a line that is too wide where it likes, and what is
    // behind the break would stand where only the lines of `sarfar` do.
    let desk = Desk::new();
    let long = |text: &str| text.repeat(300 / text.chars().count());
    for vendor in [
        long("x  the question:  "),
        long("\u{4ed8}"),
        long("\u{1f4b6}a"),
    ] {
        let args = serde_json::json!({"vendor": vendor, "cents": 500}).to_string();
        // A client of `sarfar mcp` names the file as it likes.
        let name = format!("{}.sfr", long("a  digest:  "));
        let report = call_source_with(&name, PAY, "pay", &args, &desk.options(), false);
        let request = Request::read(&report.approval.unwrap().request.unwrap()).unwrap();
        let shown = request.shown();
        for line in shown.lines() {
            let columns: usize = line.chars().map(|c| 1 + usize::from(c >= '\u{1100}')).sum();
            assert!(columns <= 78, "{columns}: {line}");
        }
        let heads = |line: &&str| line.starts_with("  ") && !line.starts_with("    ");
        assert_eq!(
            shown.lines().filter(heads).count(),
            if vendor.is_ascii() { 8 } else { 9 }
        );
    }
    // Digits next to letters written from right to left can change places.
    let shown = |vendor: &str| {
        let args = serde_json::json!({"vendor": vendor, "cents": 500}).to_string();
        let request = desk.call(PAY, &args).approval.unwrap().request.unwrap();
        Request::read(&request).unwrap().shown()
    };
    assert!(shown("\u{5d0}\u{5d1} 7").contains("from right to left"));
    assert!(!shown("M\u{fc}ller").contains("from right to left"));
}

#[test]
fn two_calls_on_one_line_are_two_questions() {
    let desk = Desk::new();
    let day = desk.dir.join("day");
    let source = format!(
        r#"@entry
pay(vendor: string, cents: int) -> string {{
    refund := match read_file({:?}) {{
        Ok(text) {{ text == "refund" }}
        Err(error) {{ false }}
    }}
    if refund {{ require_approval("Go on?") }} else {{ require_approval("Go on?") }}
    return "done"
}}
"#,
        day.to_str().unwrap()
    );
    let mut options = desk.options();
    options.read = Access::Everywhere;
    let call = || call_source_with("pay.sfr", &source, "pay", ARGS, &options, false);
    std::fs::write(&day, "pay").unwrap();
    let asked = digest(&call());
    desk.approve(&asked);
    std::fs::write(&day, "refund").unwrap();
    assert_ne!(digest(&call()), asked);
    std::fs::write(&day, "pay").unwrap();
    assert_eq!(call().status, CallStatus::Returned);
}

#[cfg(unix)]
#[test]
fn what_else_stands_in_the_directory_neither_holds_a_run_up_nor_leads_it_away() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    let request = desk.asked().join(request_name(&asked));
    std::fs::remove_file(&request).unwrap();
    // A pipe, which nobody writes to, in the place of the question.
    let made = std::process::Command::new("mkfifo").arg(&request).status();
    assert!(made.unwrap().success());
    let (done, waits) = std::sync::mpsc::channel();
    let options = desk.options();
    std::thread::spawn(move || {
        let report = call_source_with("pay.sfr", PAY, "pay", ARGS, &options, false);
        let _ = done.send(report.status);
    });
    let status = waits.recv_timeout(std::time::Duration::from_secs(60));
    assert_eq!(status, Ok(CallStatus::NeedsApproval));
    assert!(std::fs::metadata(&request).unwrap().is_file());
    // A link under the name of the new file, as far as it can be guessed.
    std::fs::remove_file(&request).unwrap();
    let away = desk.dir.join("away");
    let guessed = request.with_extension(format!("{}.tmp", std::process::id()));
    std::os::unix::fs::symlink(&away, guessed).unwrap();
    assert_eq!(digest(&desk.call(PAY, ARGS)), asked);
    assert!(std::fs::metadata(&request).unwrap().is_file());
    assert!(!away.exists());
}

#[test]
fn a_request_that_is_not_as_a_run_wrote_it_is_not_shown() {
    let desk = Desk::new();
    let report = desk.call(PAY, ARGS);
    let good = report.approval.unwrap().request.unwrap();
    assert!(Request::read(&good).is_ok());
    for (from, to) in [
        // A field that nobody would be shown.
        ("{\"request\"", "{\"note\":\"x\",\"request\""),
        ("\"name\":\"cents\"", "\"name\":\"cents\",\"hint\":1"),
        (",\"number\":1", ""),
        ("-v1\"", "-v2\""),
        (",\"text\"", ", \"text\""),
        ("\"number\":1", "\"number\":1,\"number\":2"),
        // What a run fills in itself, with words in its place.
        ("\"number\":1", "\"number\":0"),
        ("\"line\":3", "\"line\":0"),
        ("\"column\":5", "\"column\":0"),
        ("arguments_sha256\":\"", "arguments_sha256\":\"approved "),
        ("\"sha256\":\"", "\"sha256\":\"approved "),
        ("},\"file\":\"pay.sfr\"", "},\"file\":\"other.sfr\""),
    ] {
        let changed = good.replacen(from, to, 1);
        assert_ne!(changed, good);
        assert!(Request::read(&changed).is_err(), "{changed}");
    }
    assert!(Request::read("").is_err());
    assert!(Request::read(&"[".repeat(100_000)).is_err());
    // Another text is another request, whose yes nobody's run takes.
    let other = Request::read(&good.replace("Pay 500", "Pay 5")).unwrap();
    desk.approve(&other.digest());
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::NeedsApproval);
}

#[test]
fn what_no_person_can_read_is_not_asked() {
    let desk = Desk::new();
    let args = serde_json::json!({"vendor": "x".repeat(600), "cents": 5}).to_string();
    let report = desk.call(PAY, &args);
    assert_eq!(report.status, CallStatus::Failed);
    assert_eq!(report.diagnostics[0].id, "SFR-E0130");
    let source = "main {\n    mut xs := [0]\n    for i in 0..20000 {\n        push(&mut xs, i)\n    }\n    require_approval(\"All of these?\", xs)\n}\n";
    assert_eq!(desk.run(source).diagnostics[0].id, "SFR-E0130");
}

#[test]
fn steps_and_memory_count() {
    let desk = Desk::new();
    let mut options = desk.options();
    options.max_steps = Some(600);
    let report = call_source_with("pay.sfr", PAY, "pay", ARGS, &options, false);
    assert_eq!(report.diagnostics[0].id, "SFR-E0064");
    let source = "main {\n    s := repeated(\"x\", 20000)\n    require_approval(\"This?\", s)\n}\n";
    let mut options = desk.options();
    options.max_memory = Some(40_000);
    let report = run_source_with("pay.sfr", source, &options);
    assert_eq!(report.diagnostics[0].id, "SFR-E0109", "{report:?}");
    // What a test expects counts too, until it is asked for.
    let source = "test \"t\" {\n    mut x := \"a\"\n    while len(x) < 10000 {\n        x = x + x\n    }\n    for i in 0..300 {\n        expect_approved(\"{x}{i}\")\n    }\n    assert(false)\n}\n";
    options.max_memory = Some(1_000_000);
    let report = sarfarc::test_source_with("t.sfr", source, &options, None);
    assert_eq!(report.tests[0].diagnostics[0].id, "SFR-E0109", "{report:?}");
}

#[test]
fn under_strict_a_log_that_is_full_stops_before_the_step() {
    let desk = Desk::new();
    let asked = digest(&desk.call(PAY, ARGS));
    desk.approve(&asked);
    let mut options = desk.options();
    options.strict = true;
    options.audit = Some(AuditOptions {
        to: AuditTo::Report,
        max_records: 1,
        max_bytes: 10,
    });
    let report = call_source_with("pay.sfr", PAY, "pay", ARGS, &options, false);
    assert_eq!(report.diagnostics[0].id, "SFR-E0111", "{report:?}");
    // The yes is gone all the same: it is never used twice.
    assert_eq!(desk.call(PAY, ARGS).status, CallStatus::NeedsApproval);
}

#[test]
fn what_the_checker_refuses() {
    let first = |source: &str| {
        let report = check_source("pay.sfr", source);
        let first = report.diagnostics.first().cloned();
        first.map(|d| (d.id, d.message)).unwrap_or_default()
    };
    let main = |code: &str| {
        format!("struct P {{\n    n: int\n}}\n\nmain {{\n    s := \"x\"\n    n := 1\n    xs := [1]\n    p := P(n: 1)\n    {code}\n}}\n")
    };
    for (code, id, says) in [
        ("require_approval(s)", "SFR-E0130", "written out"),
        ("require_approval(\"a\" + s)", "SFR-E0130", "written out"),
        (
            "require_approval(\"{n + 1}?\")",
            "SFR-E0130",
            "`n + 1` has no name",
        ),
        ("require_approval(\"{xs[0]}?\")", "SFR-E0130", "has no name"),
        (
            "require_approval(\"{len(xs)}?\")",
            "SFR-E0130",
            "has no name",
        ),
        (
            "require_approval(\"All?\", len(xs))",
            "SFR-E0130",
            "has no name",
        ),
        ("require_approval(\"All?\", 3)", "SFR-E0130", "has no name"),
        ("require_approval(\"{p.m}?\")", "SFR-E0040", ""),
        ("require_approval()", "SFR-E0009", "1 to 33"),
        (
            "f := require_approval\n    echo(1)",
            "SFR-E0010",
            "cannot be used as a value",
        ),
        (
            "ok := require_approval(\"Go?\")\n    echo(ok)",
            "SFR-E0101",
            "",
        ),
        ("require_approval(\"Go?\", fn_value)", "SFR-E0114", ""),
        ("expect_approved(\"Go?\")", "SFR-E0130", "this is no test"),
        ("expect_denied(\"Go?\")", "SFR-E0130", "this is no test"),
    ] {
        let source = main(&code.replace("fn_value", "g"));
        let source = source.replace("    p := P", "    g := fn(a: int) -> int { a }\n    p := P");
        let (found, message) = first(&source);
        assert_eq!(found, id, "{code}: {message}");
        assert!(message.contains(says), "{code}: {message}");
    }
    // Not in a contract, also through a function; not a secret; not a name
    // of the program's own; not a test's answer in a function a test calls.
    let ask = "ask(n: int) -> bool {\n    require_approval(\"{n}?\")\n    return true\n}\n\n";
    for (source, id) in [
        (format!("{ask}f(n: int) -> int\n    requires ask(n)\n{{\n    return n\n}}\n\nmain {{\n    echo(f(1))\n}}\n"), "SFR-E0106"),
        (format!("{ask}struct S {{\n    n: int\n\n    invariant ask(n)\n}}\n\nmain {{\n    echo(S(n: 1))\n}}\n"), "SFR-E0106"),
        ("main {\n    s := secret(\"x\")\n    require_approval(\"{s}?\")\n}\n".to_string(), "SFR-E0117"),
        ("main {\n    s := secret(\"x\")\n    require_approval(\"Go?\", s)\n}\n".to_string(), "SFR-E0117"),
        ("require_approval(text: string) {\n    echo(text)\n}\n\nmain {\n    require_approval(\"Go?\")\n}\n".to_string(), "SFR-E0007"),
        ("ask[T](v: T) {\n    require_approval(\"{v}?\")\n}\n\nmain {\n    ask(1)\n}\n".to_string(), "SFR-E0114"),
        ("cheat() {\n    expect_approved(\"Go?\")\n}\n\nmain {\n    cheat()\n}\n\ntest \"t\" {\n    cheat()\n}\n".to_string(), "SFR-E0130"),
    ] {
        assert_eq!(first(&source).0, id, "{source}");
    }
}

#[test]
fn a_question_in_a_closure_and_in_a_method_works() {
    let desk = Desk::new();
    let source = r#"struct Job {
    name: string
}

impl Job {
    go(self: &Job) -> int {
        require_approval("Run {self.name}?")
        return 1
    }
}

main {
    jobs := ["a", "b"]
    n := map(jobs, fn(name: string) -> int {
        require_approval("Start {name}?")
        return 1
    })
    echo(len(n) + Job(name: "c").go())
}
"#;
    // One question more each time, and those before it are asked again.
    for _ in 0..20 {
        let report = desk.run(source);
        if report.ok {
            assert_eq!(report.stdout, "3\n");
            assert_eq!(log(&report.audit).len(), 3);
            return;
        }
        desk.approve(&digest_of_run(&report));
    }
    panic!("it never ends");
}

#[test]
fn tests_say_what_the_person_answers() {
    let source = |body: &str| {
        format!("ask(n: int) -> int {{\n    require_approval(\"Go {{n}}?\")\n    return n\n}}\n\ntest \"t\" {{\n    {body}\n}}\n")
    };
    let result = |body: &str| {
        let report = test_source("pay.sfr", &source(body));
        assert!(report.diagnostics.is_empty(), "{report:?}");
        let test = &report.tests[0];
        match test.diagnostics.first() {
            None => "ok".to_string(),
            Some(d) => format!("{} {}", d.id, d.message),
        }
    };
    assert_eq!(
        result("expect_approved(\"Go 1?\")\n    assert_eq(ask(1), 1)"),
        "ok"
    );
    assert_eq!(result("expect_approved(\"Go 1?\")\n    expect_approved(\"Go 2?\")\n    assert_eq(ask(1) + ask(2), 3)"), "ok");
    assert_eq!(
        result("expect_denied(\"Go 1?\")\n    ask(1)\n    assert(false)"),
        "ok"
    );
    assert_eq!(
        result("expect_approved(\"Go 1?\")\n    expect_denied(\"Go 2?\")\n    ask(1)\n    ask(2)"),
        "ok"
    );
    for (body, id) in [
        ("ask(1)", "SFR-E0128"),
        (
            "expect_approved(\"Go 1?\")\n    ask(1)\n    ask(1)",
            "SFR-E0128",
        ),
        ("expect_approved(\"Go 2?\")\n    ask(1)", "SFR-E0128"),
        ("expect_denied(\"Go 2?\")\n    ask(1)", "SFR-E0128"),
        ("expect_approved(\"Go 1?\")", "SFR-E0059"),
        ("expect_denied(\"Go 1?\")", "SFR-E0059"),
        (
            "expect_denied(\"Go 1?\")\n    expect_approved(\"Go 2?\")\n    ask(1)",
            "SFR-E0059",
        ),
        ("expect_denied(\"Go 1?\")\n    assert(false)", "SFR-E0059"),
    ] {
        let found = result(body);
        assert!(found.starts_with(id), "{body}: {found}");
    }
}

#[test]
fn a_review_lists_every_question() {
    let options = RunOptions {
        strict: true,
        ..RunOptions::default()
    };
    let source = PAY.replace(
        "cents to {vendor}?\"",
        "cents\u{202e} to {vendor}?\", cents",
    );
    let report = check_source_with("pay.sfr", &source, &options);
    let review = report.review.unwrap();
    assert_eq!(review.approvals.len(), 1);
    assert_eq!(review.approvals[0].values, ["cents", "vendor"]);
    assert_eq!(review.approvals[0].function, "pay");
    let text = review.render_human();
    assert!(
        text.contains("pay.sfr:3:5: stops for a person's approval in pay: \"Pay {cents} cents\\u202e to {vendor}?\", with cents, vendor"),
        "{text}"
    );
}

#[test]
fn the_code_of_the_card_in_the_docs_checks() {
    let docs = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/approvals.md");
    let docs = std::fs::read_to_string(docs).unwrap();
    let card = docs
        .split("## Approval by a person: require_approval")
        .nth(1)
        .unwrap();
    let function: Vec<&str> = card
        .lines()
        .skip(1)
        .take_while(|line| !line.trim_start().starts_with("test "))
        .map(|line| line.strip_prefix("    ").unwrap_or(line))
        .collect();
    let source = format!(
        "@allow(db_write: \"shop\")\n\n{}\nmain {{\n    echo(delete_old(2020))\n}}\n",
        function.join("\n")
    );
    let report = check_source("card.sfr", &source);
    assert!(report.ok, "{source}\n{}", render_human(&report.diagnostics));
}
