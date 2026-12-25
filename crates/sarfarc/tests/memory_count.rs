//! v0.84: the memory estimate is never below the count, so a program stops
//! at the first operation after which its values take more than the limit,
//! whatever they are and whether an audit log is written, and the peak in a
//! log is never above the largest count and less than an eighth of itself,
//! or 1 KiB, below it. Before, some of what a program holds was seen only at
//! the next count: an entry of a set, the node of a new map, the values a
//! contract's check is given, and the room of the interpreter's own lists.
//!
//! A debug build tests the estimate itself too, at every count and now and
//! then between them (`Vm::verify_estimate`), in every test that sets a
//! memory limit or writes an audit log.

use sarfarc::{
    render_human, run_source_with, AuditOptions, AuditTo, Report, RunOptions, DEFAULT_AUDIT_BYTES,
    DEFAULT_AUDIT_RECORDS,
};

fn run(src: &str, max_memory: Option<u64>, audited: bool) -> Report {
    let options = RunOptions {
        max_memory,
        audit: audited.then_some(AuditOptions {
            to: AuditTo::Report,
            max_records: DEFAULT_AUDIT_RECORDS,
            max_bytes: DEFAULT_AUDIT_BYTES,
        }),
        ..RunOptions::default()
    };
    run_source_with("m.sfr", src, &options)
}

fn peak(report: &Report) -> u64 {
    let end = serde_json::to_value(report.audit.last().unwrap()).unwrap();
    end["memory_peak"].as_u64().unwrap()
}

/// The count that the message of a memory stop names.
fn count(report: &Report) -> u64 {
    let diag = &report.diagnostics[0];
    assert_eq!(
        diag.id,
        "SFR-E0109",
        "{}",
        render_human(&report.diagnostics)
    );
    let rest = diag.message.split_once("would take ").unwrap().1;
    rest.split_once(' ').unwrap().0.parse().unwrap()
}

/// A run under `limit`, which is the same whether a log is written.
fn stopped_at(src: &str, limit: u64) -> Report {
    let (plain, audited) = (run(src, Some(limit), false), run(src, Some(limit), true));
    assert_eq!(plain.diagnostics, audited.diagnostics, "limit {limit}");
    assert_eq!(plain.stdout, audited.stdout, "limit {limit}");
    plain
}

/// The largest count of `src`, found by its stops from `limit` on: each
/// names a count above its limit, which is then the next limit.
fn largest(src: &str, mut limit: u64) -> u64 {
    loop {
        let plain = stopped_at(src, limit);
        if plain.ok {
            return limit;
        }
        let next = count(&plain);
        assert!(next > limit, "{next} is not above {limit}");
        limit = next;
    }
}

const PROGRAMS: &[(&str, &str)] = &[
    (
        "entries of sets and maps",
        r#"main {
    mut s: Set[int] := {}
    mut m: Map[string, [int]] := {}
    for i in 0..60 {
        s.insert(i)
        m.insert("k{i}", [i, i])
        if i % 3 == 0 {
            s.remove(i / 2)
            m.remove("k{i / 2}")
        }
    }
    echo(s.len() + m.len())
}
"#,
    ),
    (
        "loops over the keys of maps, inside one another",
        r#"main {
    mut m: Map[string, int] := {}
    for i in 0..12 {
        m.insert(repeated("k", i * 20), i)
    }
    mut n := 0
    for a, x in clone(m) {
        for b in clone(m) {
            n = n + len(a) + len(b) + x
        }
    }
    for a, x in &mut m {
        x = x + len(a)
    }
    echo(n)
}
"#,
    ),
    (
        "a deep recursion with loops, that ends",
        r#"deep(n: int) -> int {
    mut t := 0
    for i in [n, n] {
        repeat 1 {
            if n > 0 && i > 0 && t == 0 {
                t = t + deep(n - 1)
            }
        }
    }
    return t + 1
}

main {
    echo(deep(40))
    echo(deep(40))
}
"#,
    ),
    (
        "values that a contract looks at",
        r#"struct Line {
    name: string,
    cents: int

    invariant cents >= 0
}

double(xs: [int]) -> [int]
    ensures len(result) == 2 * len(xs)
{
    mut out := xs
    for x in clone(out) {
        push(&mut out, x)
    }
    return out
}

main {
    mut lines: [Line] := []
    for i in 0..10 {
        push(&mut lines, Line(name: repeated("n", i), cents: i))
    }
    echo(len(double(double(to_array(0..30)))) + len(lines))
}
"#,
    ),
    (
        "closures, and what they captured",
        r#"main {
    names := ["ada", "grace", "edsger"]
    mut fs: [fn(int) -> string] := []
    for i in 0..8 {
        mine := clone(names)
        push(&mut fs, fn(n) { mine[n % 3] + "{i}" })
    }
    mut text := ""
    for i, f in fs {
        text = text + f(i)
    }
    echo(text)
}
"#,
    ),
    (
        "texts that grow, and values taken out and put back",
        r#"main {
    mut parts := ["a"]
    mut text := ""
    for i in 0..50 {
        text = "{text}{i}, {i % 2 == 0} and {1.50d}"
        push(&mut parts, "{len(text)}")
        if i % 5 == 4 {
            last := pop(&mut parts)
            parts[0] = last + text
        }
    }
    taken := parts
    parts = [text]
    echo(len(taken) + len(parts) + len(text))
}
"#,
    ),
];

#[test]
fn a_stop_is_the_same_with_and_without_a_log_and_the_peak_is_near_the_largest_count() {
    for (what, src) in PROGRAMS {
        let whole = run(src, None, true);
        assert!(whole.ok, "{what}: {}", render_human(&whole.diagnostics));
        let peak = peak(&whole);
        for part in 1..8 {
            let limit = peak * part / 8;
            assert!(count(&stopped_at(src, limit)) > limit, "{what}: {limit}");
        }
        let largest = largest(src, peak - 1);
        assert!(peak <= largest, "{what}: a peak of {peak} above {largest}");
        assert!(
            largest < peak + (peak / 8).max(1024),
            "{what}: a peak of {peak} for {largest}"
        );
        // A limit changes no count: under the least one, the log says the
        // same peak or a nearer one.
        let limited = run(src, Some(largest), true);
        assert!(limited.ok, "{what}");
        assert_eq!(limited.stdout, whole.stdout, "{what}");
    }
}

/// Where the values stay as large as they are, however long the program
/// runs: the estimate takes off what goes, so the peak does not creep.
#[test]
fn a_long_loop_has_the_peak_of_a_short_one() {
    let src = |turns: u64| {
        format!(
            "square(n: int) -> int {{\n    return n * n % 7\n}}\n\nmain {{\n    mut total := 0\n    for i in 0..{turns} {{\n        n := i % 10\n        if n > 4 && total != 3 {{\n            total = total + square(n)\n        }}\n    }}\n    echo(total)\n}}\n"
        )
    };
    let (short, long) = (src(20), src(20_000));
    assert_eq!(
        peak(&run(&short, None, true)),
        peak(&run(&long, None, true))
    );
    let need = largest(&short, 1);
    assert!(run(&long, Some(need), false).ok);
    assert_eq!(count(&run(&long, Some(need - 1), false)), need);
}
