//! The decoder and the encoder on their own, without the interpreter:
//! every strict rule, the bounds on work and depth, a round trip over
//! generated types and values, and a fuzz run over random and damaged
//! documents. `tests/json.rs` tests the same rules through programs.

use super::*;
use crate::money::CURRENCIES;

/// A codec under construction.
#[derive(Default)]
struct Build {
    shapes: Vec<Shape>,
    defaults: usize,
}

impl Build {
    fn add(&mut self, shape: Shape) -> usize {
        self.shapes.push(shape);
        self.shapes.len() - 1
    }

    fn field(name: &str, shape: usize) -> Field {
        Field {
            name: name.into(),
            shape,
            default: None,
        }
    }

    fn record(name: &str, fields: Vec<Field>) -> Record {
        let display = name.rsplit('.').next().unwrap_or(name).to_string();
        Record::new(name.into(), display, fields)
    }

    fn structure(&mut self, name: &str, fields: Vec<Field>) -> usize {
        self.add(Shape::Struct(Build::record(name, fields)))
    }

    fn enumeration(&mut self, name: &str, variants: Vec<Record>) -> usize {
        let by_name = variants
            .iter()
            .enumerate()
            .map(|(i, v)| (v.display.clone(), i))
            .collect();
        self.add(Shape::Enum {
            ty: name.into(),
            display: name.into(),
            variants,
            by_name,
        })
    }

    fn codec(self, root: usize) -> Codec {
        Codec {
            shapes: self.shapes,
            root,
            target: "T".into(),
            defaults: self.defaults,
            numbers: true,
        }
    }
}

fn scalar(shape: Shape) -> Codec {
    let mut b = Build::default();
    let root = b.add(shape);
    b.codec(root)
}

/// The arguments of a call (`numbers: false`): a decimal and an amount are
/// strings, and everything else is read as before.
#[test]
fn a_codec_without_numbers_takes_decimals_only_as_strings() {
    let strict = |shape: Shape| Codec {
        numbers: false,
        ..scalar(shape)
    };
    let refused = |at: &str, found: &str, column: u32| {
        Err(format!("{at}: expected a decimal as a string, such as \"19.99\", found the number {found}: a JSON number may have lost digits in a float before it got here (line 1, column {column})"))
    };
    let decimal = strict(Shape::Decimal);
    assert_eq!(
        decode("\"19.990\"", &decimal),
        Ok(Tree::Decimal(dec("19.990")))
    );
    for number in ["19.99", "0", "-1", "1e2", "0.1234567890123456789"] {
        assert_eq!(decode(number, &decimal), refused("$", number, 1));
    }
    // Of a long number a short piece is quoted.
    let long = decode(&"1".repeat(900), &decimal).unwrap_err();
    assert!(long.len() < 250, "{long}");
    // No number at all, and one JSON does not have.
    assert_eq!(
        decode("true", &decimal).unwrap_err(),
        "$: expected a decimal as a string, such as \"19.99\", found true (line 1, column 1)"
    );
    assert!(decode("01", &decimal).unwrap_err().contains("leading zero"));
    let money = strict(Shape::Money(None));
    assert!(decode(r#"{"amount": "5", "currency": "EUR"}"#, &money).is_ok());
    assert_eq!(
        decode(r#"{"amount": 5, "currency": "EUR"}"#, &money),
        refused("$.amount", "5", 12)
    );
    assert_eq!(
        decode(r#"{"amount": null, "currency": "EUR"}"#, &money).unwrap_err(),
        "$.amount: expected the amount as a decimal in a string, such as \"19.99\", found null (line 1, column 12)"
    );
    assert_eq!(decode("7", &strict(Shape::Int)), Ok(Tree::Int(7)));
    assert_eq!(decode("1.5", &strict(Shape::Float)), Ok(Tree::Float(1.5)));
}

fn dec(text: &str) -> Dec {
    Dec::parse(text).unwrap()
}

/// `struct Line { account: string, amount: money, note: Option[string] }`
/// and `struct Entry { id: int, date: date, lines: [Line], rate: decimal,
/// posted: bool := <default 0> }`.
fn entry() -> Codec {
    let mut b = Build::default();
    let string = b.add(Shape::Str);
    let money = b.add(Shape::Money(None));
    let note = b.add(Shape::Option(string));
    let line = b.structure(
        "Line",
        vec![
            Build::field("account", string),
            Build::field("amount", money),
            Build::field("note", note),
        ],
    );
    let lines = b.add(Shape::Array(line));
    let int = b.add(Shape::Int);
    let date = b.add(Shape::Date);
    let decimal = b.add(Shape::Decimal);
    let boolean = b.add(Shape::Bool);
    let mut posted = Build::field("posted", boolean);
    posted.default = Some(0);
    b.defaults = 1;
    let root = b.structure(
        "Entry",
        vec![
            Build::field("id", int),
            Build::field("date", date),
            Build::field("lines", lines),
            Build::field("rate", decimal),
            posted,
        ],
    );
    b.codec(root)
}

const ENTRY: &str = r#"{
  "id": 7,
  "date": "2026-12-15",
  "lines": [
    {"account": "1000", "amount": {"amount": "19.99", "currency": "EUR"}, "note": "x"},
    {"account": "2000", "amount": {"amount": -19.99, "currency": "EUR"}}
  ],
  "rate": 0.19
}"#;

fn err(text: &str, codec: &Codec) -> String {
    match decode(text, codec) {
        Ok(tree) => panic!("`{text}` was read as {tree:?}"),
        Err(message) => message,
    }
}

#[test]
fn a_document_is_read_into_its_type() {
    let tree = decode(ENTRY, &entry()).unwrap();
    let eur = |text: &str| Tree::Money(Money::new(dec(text), "EUR").unwrap());
    assert_eq!(
        tree,
        Tree::Struct(vec![
            Tree::Int(7),
            Tree::Date(Date::from_ymd(2026, 12, 15).unwrap()),
            Tree::List(vec![
                Tree::Struct(vec![
                    Tree::Str("1000".into()),
                    eur("19.99"),
                    Tree::Some(Box::new(Tree::Str("x".into()))),
                ]),
                // A field of an `Option` type that is left out is `None`.
                Tree::Struct(vec![Tree::Str("2000".into()), eur("-19.99"), Tree::None]),
            ]),
            Tree::Decimal(dec("0.19")),
            // A field with a default that is left out gets the default.
            Tree::Default(0),
        ])
    );
}

#[test]
fn errors_name_the_path_what_was_expected_and_what_was_found() {
    let codec = entry();
    let cases = [
        (
            ENTRY.replace("\"19.99\"", "true"),
            "$.lines[0].amount.amount: expected the amount as a decimal (a number, or a string such as \"19.99\"), found true (line 5, column 46)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": \"7\""),
            "$.id: expected an int, found the string \"7\" (line 2, column 9)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": 7.0"),
            "$.id: expected an int, found the number 7.0: an int is written without a point or an exponent (line 2, column 9)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": 1e3"),
            "$.id: expected an int, found the number 1e3: an int is written without a point or an exponent (line 2, column 9)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": 9223372036854775808"),
            "$.id: the number 9223372036854775808 is outside the 64-bit range of an int (line 2, column 9)",
        ),
        (
            ENTRY.replace("\"id\": 7,", ""),
            "$: missing field \"id\" of `Entry`: expected an int (line 1, column 1)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": 7, \"idd\": 8"),
            "$: unknown field \"idd\": `Entry` has \"id\", \"date\", \"lines\", \"rate\", \"posted\" (line 2, column 12)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": 7, \"id\": 8"),
            "$: the field \"id\" is written twice (line 2, column 12)",
        ),
        (
            ENTRY.replace("\"id\": 7", "\"id\": null"),
            "$.id: expected an int, found null (line 2, column 9)",
        ),
        (
            ENTRY.replace("2026-12-15", "2026-02-30"),
            "$.date: expected a date string such as \"2026-12-15\" (YYYY-MM-DD, a day the calendar has), found the string \"2026-02-30\" (line 3, column 11)",
        ),
        (
            ENTRY.replace("2026-12-15", "15.12.2026"),
            "$.date: expected a date string such as \"2026-12-15\" (YYYY-MM-DD, a day the calendar has), found the string \"15.12.2026\" (line 3, column 11)",
        ),
        (
            ENTRY.replace("-19.99", "-19.999"),
            "$.lines[1].amount.amount: the amount -19.999 is finer than the minor unit of EUR, which has 2 decimal places: nothing is rounded (line 6, column 46)",
        ),
        (
            ENTRY.replace("\"currency\": \"EUR\"}}", "\"currency\": \"EUX\"}}"),
            "$.lines[1].amount.currency: unknown currency \"EUX\": expected an ISO 4217 code of SARFAR's table, such as \"EUR\" (line 6, column 66)",
        ),
        (
            ENTRY.replace("0.19", "0.1234567890123456789"),
            "$.rate: the number 0.1234567890123456789 has more than 18 places after the point, and a decimal holds 18: nothing is rounded (line 8, column 11)",
        ),
        (
            ENTRY.replace("0.19\n}", "0.19\n} x"),
            "$: unexpected text after the JSON value: found `x`. A document is one value (line 9, column 3)",
        ),
        (
            ENTRY.replace("\"note\": \"x\"", "\"note\": 1"),
            "$.lines[0].note: expected a string or null, found the number 1 (line 5, column 83)",
        ),
    ];
    for (text, expected) in cases {
        assert_eq!(err(&text, &codec), expected, "{text}");
    }
}

#[test]
fn null_is_none_only_for_an_option() {
    let codec = entry();
    let with_null = ENTRY.replace("\"note\": \"x\"", "\"note\": null");
    let Tree::Struct(fields) = decode(&with_null, &codec).unwrap() else {
        panic!()
    };
    let Tree::List(lines) = &fields[2] else {
        panic!()
    };
    assert_eq!(
        lines[0],
        Tree::Struct(vec![
            Tree::Str("1000".into()),
            Tree::Money(Money::new(dec("19.99"), "EUR").unwrap()),
            Tree::None
        ])
    );
    // A field with a default takes no `null`: the default is for a field
    // that is left out.
    let message = err(&ENTRY.replace("0.19", "0.19, \"posted\": null"), &codec);
    assert_eq!(
        message,
        "$.posted: expected true or false, found null (line 8, column 27)"
    );
}

#[test]
fn nothing_is_converted_between_kinds() {
    for (shape, text, expected) in [
        (Shape::Int, "\"12\"", "$: expected an int, found the string \"12\" (line 1, column 1)"),
        (Shape::Int, "true", "$: expected an int, found true (line 1, column 1)"),
        (Shape::Bool, "1", "$: expected true or false, found the number 1 (line 1, column 1)"),
        (Shape::Bool, "\"true\"", "$: expected true or false, found the string \"true\" (line 1, column 1)"),
        (Shape::Str, "12", "$: expected a string, found the number 12 (line 1, column 1)"),
        (Shape::Float, "\"1.5\"", "$: expected a float, found the string \"1.5\" (line 1, column 1)"),
        (Shape::Date, "20261215", "$: expected a date string such as \"2026-12-15\", found the number 20261215 (line 1, column 1)"),
        (Shape::Decimal, "true", "$: expected a decimal (a number, or a string such as \"19.99\"), found true (line 1, column 1)"),
        (Shape::Decimal, "[1]", "$: expected a decimal (a number, or a string such as \"19.99\"), found an array (line 1, column 1)"),
        (Shape::Str, "{}", "$: expected a string, found an object (line 1, column 1)"),
        (Shape::Int, "", "$: expected an int, found the end of the text (line 1, column 1)"),
        (Shape::Int, "  \n ", "$: expected an int, found the end of the text (line 2, column 2)"),
    ] {
        assert_eq!(err(text, &scalar(shape)), expected, "{text}");
    }
}

#[test]
fn only_the_json_of_rfc_8259_is_read() {
    let int = scalar(Shape::Int);
    let float = scalar(Shape::Float);
    let string = scalar(Shape::Str);
    for (codec, text, expected) in [
        (&int, "+1", "$: expected an int, found `+` (a JSON number does not start with `+`) (line 1, column 1)"),
        (&int, "01", "$: the number 01 has a leading zero, which JSON does not allow (line 1, column 1)"),
        (&int, "-01", "$: the number -01 has a leading zero, which JSON does not allow (line 1, column 1)"),
        (&int, "1 // one", "$: unexpected text after the JSON value: found `/` (JSON has no comments). A document is one value (line 1, column 3)"),
        (&int, "/* one */ 1", "$: expected an int, found `/` (JSON has no comments) (line 1, column 1)"),
        (&int, "1 2", "$: unexpected text after the JSON value: found the number 2. A document is one value (line 1, column 3)"),
        (&int, "0x10", "$: unexpected text after the JSON value: found `x10`. A document is one value (line 1, column 2)"),
        (&int, "-", "$: expected a number, found the number - (line 1, column 1)"),
        (&int, "\u{feff}1", "$: expected an int, found a byte order mark (U+FEFF), which JSON does not allow (line 1, column 1)"),
        (&int, "1\u{a0}", "$: unexpected text after the JSON value: found `\u{a0}`. A document is one value (line 1, column 2)"),
        (&float, "NaN", "$: expected a float, found `NaN`, which is not a JSON number (line 1, column 1)"),
        (&float, "Infinity", "$: expected a float, found `Infinity`, which is not a JSON number (line 1, column 1)"),
        (&float, "-Infinity", "$: expected a number, found `-Infinity`, which is not a JSON number (line 1, column 1)"),
        (&float, "1.", "$: the number 1. has no digit after its point (line 1, column 1)"),
        (&float, ".5", "$: expected a float, found `.` (line 1, column 1)"),
        (&float, "1e", "$: the number 1e has no digit in its exponent (line 1, column 1)"),
        (&float, "1e+", "$: the number 1e+ has no digit in its exponent (line 1, column 1)"),
        (&float, "1e999", "$: the number 1e999 is outside the range of a float (line 1, column 1)"),
        (&string, "'a'", "$: expected a string, found `'` (a JSON string is written with double quotes) (line 1, column 1)"),
        (&string, "\"a", "$: this string never ends: expected `\"` (line 1, column 1)"),
        (&string, "\"a\\", "$: this string never ends: expected `\"` (line 1, column 1)"),
        (&string, "\"a\tb\"", "$: a string cannot hold the control character U+0009 as it is: write it as \\u0009 (line 1, column 3)"),
        (&string, "\"a\nb\"", "$: a string cannot hold the control character U+000A as it is: write it as \\u000a (line 1, column 3)"),
        (&string, "\"\\x41\"", "$: `\\x` is not an escape JSON has: write one of \\\" \\\\ \\/ \\b \\f \\n \\r \\t \\uXXXX (line 1, column 2)"),
        (&string, "\"\\u12\"", "$: `\\u` needs four hex digits, as in \\u00e9 (line 1, column 2)"),
        (&string, "\"\\ud83d\"", "$: \\ud83d is half of a surrogate pair on its own, which is no character (line 1, column 2)"),
        (&string, "\"\\ude00\"", "$: \\ude00 is half of a surrogate pair on its own, which is no character (line 1, column 2)"),
        (&string, "\"\\ud83d\\u0041\"", "$: \\ud83d is half of a surrogate pair on its own, which is no character (line 1, column 2)"),
        (&string, "\"a\" \"b\"", "$: unexpected text after the JSON value: found the string \"b\". A document is one value (line 1, column 5)"),
        (&string, "nul", "$: expected a string, found `nul` (line 1, column 1)"),
        (&string, "truefalse", "$: expected a string, found `truefalse` (line 1, column 1)"),
    ] {
        assert_eq!(err(text, codec), expected, "{text}");
    }
    // What RFC 8259 does allow.
    assert_eq!(decode(" \t\r\n-0 ", &int), Ok(Tree::Int(0)));
    assert_eq!(
        decode("-9223372036854775808", &int),
        Ok(Tree::Int(i64::MIN))
    );
    assert_eq!(decode("1E+2", &float), Ok(Tree::Float(100.0)));
    assert_eq!(decode("-0.0", &float), Ok(Tree::Float(-0.0)));
    assert_eq!(
        decode(r#""\"\\\/\b\f\n\r\t\u00e9\ud83d\ude00\u0000""#, &string),
        Ok(Tree::Str("\"\\/\u{8}\u{c}\n\r\té😀\0".into()))
    );
    assert_eq!(
        decode("\"é😀\u{7f}\u{2028}\"", &string),
        Ok(Tree::Str("é😀\u{7f}\u{2028}".into()))
    );
}

#[test]
fn a_decimal_is_its_digits_never_a_float() {
    let codec = scalar(Shape::Decimal);
    let read = |text: &str| match decode(text, &codec) {
        Ok(Tree::Decimal(d)) => d,
        other => panic!("{text}: {other:?}"),
    };
    // The places are kept as written.
    assert_eq!(read("0.1"), Dec { coeff: 1, scale: 1 });
    assert_eq!(
        read("19.990"),
        Dec {
            coeff: 19990,
            scale: 3
        }
    );
    assert_eq!(
        read("\"19.990\""),
        Dec {
            coeff: 19990,
            scale: 3
        }
    );
    assert_eq!(read("-0"), Dec { coeff: 0, scale: 0 });
    assert_eq!(read("5"), Dec { coeff: 5, scale: 0 });
    // What no float holds.
    assert_eq!(
        read("0.100000000000000001"),
        Dec {
            coeff: 100_000_000_000_000_001,
            scale: 18
        }
    );
    assert_eq!(
        read("170141183460469231731687303715884105727"),
        Dec {
            coeff: i128::MAX,
            scale: 0
        }
    );
    assert_eq!(
        read("\"-170141183460469231731.687303715884105727\""),
        Dec {
            coeff: -i128::MAX,
            scale: 18
        }
    );
    // An exponent moves the point, exactly.
    assert_eq!(read("1e-2"), Dec { coeff: 1, scale: 2 });
    assert_eq!(
        read("1.50e1"),
        Dec {
            coeff: 150,
            scale: 1
        }
    );
    assert_eq!(
        read("1.5E3"),
        Dec {
            coeff: 1500,
            scale: 0
        }
    );
    assert_eq!(
        read("\"25e-1\""),
        Dec {
            coeff: 25,
            scale: 1
        }
    );
    assert_eq!(read("0e99"), Dec { coeff: 0, scale: 0 });
    assert_eq!(
        read("1e+01"),
        Dec {
            coeff: 10,
            scale: 0
        }
    );
    for (text, why) in [
        (
            "170141183460469231731687303715884105728",
            "is too large for a decimal",
        ),
        ("1e39", "is too large for a decimal"),
        ("1e99999999999999999999", "is too large for a decimal"),
        ("1e-19", "has more than 18 places"),
        ("0e-19", "has more than 18 places"),
        ("1e-99999999999999999999", "has more than 18 places"),
        ("0.0000000000000000001", "has more than 18 places"),
    ] {
        let message = err(text, &codec);
        assert!(message.contains(why), "{text}: {message}");
    }
    // A string holds a decimal only in the form of a JSON number.
    for text in [
        "\"\"",
        "\" 1\"",
        "\"1 \"",
        "\"+1\"",
        "\"01\"",
        "\"1,5\"",
        "\"1.\"",
        "\".5\"",
        "\"NaN\"",
        "\"1_000\"",
        "\"1d\"",
        "\"0x1\"",
        "\"１\"",
        "\"1e\"",
    ] {
        let message = err(text, &codec);
        assert!(
            message.starts_with("$: expected a decimal, found the string"),
            "{text}: {message}"
        );
    }
}

#[test]
fn money_is_an_amount_and_a_currency_and_nothing_else() {
    let any = scalar(Shape::Money(None));
    let eur = scalar(Shape::Money(Some("EUR")));
    let read = |text: &str, codec: &Codec| match decode(text, codec) {
        Ok(Tree::Money(m)) => m.to_text(),
        other => panic!("{text}: {other:?}"),
    };
    assert_eq!(
        read(r#"{"amount": "19.99", "currency": "EUR"}"#, &any),
        "EUR 19.99"
    );
    assert_eq!(
        read(r#"{"currency": "USD", "amount": 5}"#, &any),
        "USD 5.00"
    );
    assert_eq!(
        read(r#"{"amount": 19.9, "currency": "EUR"}"#, &eur),
        "EUR 19.90"
    );
    assert_eq!(
        read(r#"{"amount": "1.500", "currency": "KWD"}"#, &any),
        "KWD 1.500"
    );
    assert_eq!(
        read(r#"{"amount": 500, "currency": "JPY"}"#, &any),
        "JPY 500"
    );
    // Zeros past the minor unit are no finer amount.
    assert_eq!(
        read(r#"{"amount": "1.5000", "currency": "EUR"}"#, &any),
        "EUR 1.50"
    );
    for (codec, text, expected) in [
        (&any, r#"{"amount": 0.5, "currency": "JPY"}"#, "$.amount: the amount 0.5 is finer than the minor unit of JPY, which has 0 decimal places: nothing is rounded (line 1, column 12)"),
        (&eur, r#"{"amount": 1, "currency": "USD"}"#, "$.currency: expected an amount in EUR, found one in USD: nothing is converted (line 1, column 27)"),
        (&any, r#"{"amount": 1, "currency": "eur"}"#, "$.currency: unknown currency \"eur\": expected an ISO 4217 code of SARFAR's table, such as \"EUR\" (line 1, column 27)"),
        (&any, r#"{"amount": 1}"#, "$: missing field \"currency\" of an amount of money (line 1, column 1)"),
        (&any, r#"{"currency": "EUR"}"#, "$: missing field \"amount\" of an amount of money (line 1, column 1)"),
        (&any, r#"{"amount": 1, "currency": "EUR", "value": 1}"#, "$: unknown field \"value\": an amount of money has \"amount\" and \"currency\" (line 1, column 34)"),
        (&any, r#"{"amount": 1, "amount": 2, "currency": "EUR"}"#, "$: the field \"amount\" is written twice (line 1, column 15)"),
        (&any, r#"{"amount": 1, "currency": "EUR", "currency": "USD"}"#, "$: the field \"currency\" is written twice (line 1, column 34)"),
        (&any, r#"{"amount": 1, "currency": 978}"#, "$.currency: expected the currency as a string of its ISO 4217 code, such as \"EUR\", found the number 978 (line 1, column 27)"),
        (&any, "19.99", "$: expected an amount of money, such as {\"amount\": \"19.99\", \"currency\": \"EUR\"}, found the number 19.99 (line 1, column 1)"),
        (&eur, "\"EUR 19.99\"", "$: expected an amount of money in EUR, such as {\"amount\": \"19.99\", \"currency\": \"EUR\"}, found the string \"EUR 19.99\" (line 1, column 1)"),
        (&any, r#"{"amount": null, "currency": "EUR"}"#, "$.amount: expected the amount as a decimal (a number, or a string such as \"19.99\"), found null (line 1, column 12)"),
    ] {
        assert_eq!(err(text, codec), expected, "{text}");
    }
}

#[test]
fn arrays_sets_tuples_and_maps() {
    let mut b = Build::default();
    let int = b.add(Shape::Int);
    let string = b.add(Shape::Str);
    let date = b.add(Shape::Date);
    let ints = b.add(Shape::Array(int));
    let set = b.add(Shape::Set(string));
    let pair = b.add(Shape::Tuple(vec![int, string]));
    let by_name = b.add(Shape::Map {
        key: string,
        value: int,
    });
    let by_day = b.add(Shape::Map {
        key: date,
        value: ints,
    });
    let with = |root: usize| Codec {
        shapes: b.shapes.clone(),
        root,
        target: "T".into(),
        defaults: 0,
        numbers: true,
    };
    assert_eq!(
        decode("[1, 2,3]", &with(ints)),
        Ok(Tree::List(vec![Tree::Int(1), Tree::Int(2), Tree::Int(3)]))
    );
    assert_eq!(decode("[ ]", &with(ints)), Ok(Tree::List(Vec::new())));
    assert_eq!(
        decode(r#"["b", "a"]"#, &with(set)),
        Ok(Tree::Set(
            [Key::Str("a".into()), Key::Str("b".into())]
                .into_iter()
                .collect()
        ))
    );
    assert_eq!(
        decode(r#"[1, "a"]"#, &with(pair)),
        Ok(Tree::List(vec![Tree::Int(1), Tree::Str("a".into())]))
    );
    let Ok(Tree::Map(map)) = decode(r#"{"b": 2, "a": 1, "": 0}"#, &with(by_name)) else {
        panic!()
    };
    assert_eq!(
        map.keys().cloned().collect::<Vec<_>>(),
        [
            Key::Str("".into()),
            Key::Str("a".into()),
            Key::Str("b".into())
        ]
    );
    assert!(decode(r#"{"2026-12-15": [1], "2024-02-29": []}"#, &with(by_day)).is_ok());
    for (root, text, expected) in [
        (ints, "[1, 2,]", "$: expected a value after `,`, found `]`: JSON has no trailing comma (line 1, column 7)"),
        (ints, "[1 2]", "$: expected `,` or `]`, found the number 2 (line 1, column 4)"),
        (ints, "[1, 2", "$: expected `,` or `]`, found the end of the text (line 1, column 6)"),
        (ints, "[,1]", "$[0]: expected an int, found `,` (line 1, column 2)"),
        (ints, "[1, \"2\"]", "$[1]: expected an int, found the string \"2\" (line 1, column 5)"),
        (ints, "{}", "$: expected an array, found an object (line 1, column 1)"),
        (set, r#"["a", "b", "a"]"#, "$[2]: this value is in the array twice, and the array is read as a set: every element of a set is written once (line 1, column 12)"),
        (set, r#"["a", "\u0061"]"#, "$[1]: this value is in the array twice, and the array is read as a set: every element of a set is written once (line 1, column 7)"),
        (pair, "[1]", "$: expected an array of 2 elements, found one of 1 (line 1, column 1)"),
        (pair, r#"[1, "a", 2]"#, "$: expected an array of 2 elements, found one more (line 1, column 10)"),
        (pair, r#"["a", 1]"#, "$[0]: expected an int, found the string \"a\" (line 1, column 2)"),
        (by_name, r#"{"a": 1, "a": 2}"#, "$: the key \"a\" is written twice (line 1, column 10)"),
        (by_name, r#"{"a": 1, "\u0061": 2}"#, "$: the key \"a\" is written twice (line 1, column 10)"),
        (by_name, r#"{"a": 1,}"#, "$: expected a key after `,`, found `}`: JSON has no trailing comma (line 1, column 9)"),
        (by_name, r#"{a: 1}"#, "$: expected a key in double quotes, found `a` (line 1, column 2)"),
        (by_name, r#"{"a" 1}"#, "$: expected `:` after the key, found the number 1 (line 1, column 6)"),
        (by_name, r#"{"a": 1 "b": 2}"#, "$: expected `,` or `}`, found the string \"b\" (line 1, column 9)"),
        (by_name, r#"{"a b": "x"}"#, "$[\"a b\"]: expected an int, found the string \"x\" (line 1, column 9)"),
        (by_name, "[]", "$: expected an object, found an array (line 1, column 1)"),
        (by_day, r#"{"2026-13-01": []}"#, "$: expected a date as the key, such as \"2026-12-15\", found \"2026-13-01\" (line 1, column 2)"),
        (by_day, r#"{"2026-12-15": [true]}"#, "$[\"2026-12-15\"][0]: expected an int, found true (line 1, column 17)"),
    ] {
        assert_eq!(err(text, &with(root)), expected, "{text}");
    }
}

/// `enum Shape { Empty, Circle(radius: int), Rect(w: int, h: int) }`.
fn shape_enum() -> Codec {
    let mut b = Build::default();
    let int = b.add(Shape::Int);
    let root = b.enumeration(
        "Shape",
        vec![
            Build::record("Shape.Empty", Vec::new()),
            Build::record("Shape.Circle", vec![Build::field("radius", int)]),
            Build::record(
                "Shape.Rect",
                vec![Build::field("w", int), Build::field("h", int)],
            ),
        ],
    );
    b.codec(root)
}

#[test]
fn an_enum_has_one_shape_for_each_kind_of_variant() {
    let codec = shape_enum();
    assert_eq!(
        decode("\"Empty\"", &codec),
        Ok(Tree::Variant(0, Vec::new()))
    );
    assert_eq!(
        decode(r#"{"Circle": {"radius": 2}}"#, &codec),
        Ok(Tree::Variant(1, vec![Tree::Int(2)]))
    );
    assert_eq!(
        decode(r#"{"Rect": {"h": 3, "w": 2}}"#, &codec),
        Ok(Tree::Variant(2, vec![Tree::Int(2), Tree::Int(3)]))
    );
    for (text, expected) in [
        ("\"empty\"", "$: unknown variant \"empty\" of `Shape`: expected a variant of `Shape` (\"Empty\", {\"Circle\": {...}}, {\"Rect\": {...}}) (line 1, column 1)"),
        ("\"Circle\"", "$: the variant `Circle` of `Shape` has fields: expected {\"Circle\": {...}}, found the string \"Circle\" (line 1, column 1)"),
        (r#"{"Empty": {}}"#, "$: the variant `Empty` of `Shape` has no fields: expected the string \"Empty\", found an object (line 1, column 1)"),
        (r#"{"Circle": {"radius": 2}, "Rect": {"w": 1, "h": 1}}"#, "$: expected `}`: an enum value is an object with one key, the name of its variant, found `,` (line 1, column 25)"),
        (r#"{"Circle": 2}"#, "$.Circle: expected an object with the fields of `Circle`, found the number 2 (line 1, column 12)"),
        (r#"{"Circle": {"r": 2}}"#, "$.Circle: unknown field \"r\": `Circle` has \"radius\" (line 1, column 13)"),
        (r#"{"Circle": {}}"#, "$.Circle: missing field \"radius\" of `Circle`: expected an int (line 1, column 12)"),
        (r#"{"Rect": {"w": 1, "h": true}}"#, "$.Rect.h: expected an int, found true (line 1, column 24)"),
        ("{}", "$: expected the name of a variant of `Shape` as the one key, found `}` (line 1, column 2)"),
        ("0", "$: expected a variant of `Shape` (\"Empty\", {\"Circle\": {...}}, {\"Rect\": {...}}), found the number 0 (line 1, column 1)"),
        ("null", "$: expected a variant of `Shape` (\"Empty\", {\"Circle\": {...}}, {\"Rect\": {...}}), found null (line 1, column 1)"),
    ] {
        assert_eq!(err(text, &codec), expected, "{text}");
    }
}

#[test]
fn a_message_is_bounded_whatever_the_document_holds() {
    let codec = entry();
    let long = "x".repeat(100_000);
    // A long unknown key, a long string where a number belongs, a long
    // number, and a long path.
    for text in [
        format!("{{\"{long}\": 1}}"),
        ENTRY.replace("\"id\": 7", &format!("\"id\": \"{long}\"")),
        ENTRY.replace("\"id\": 7", &format!("\"id\": 1{}", "0".repeat(900))),
        ENTRY.replace("2026-12-15", &long),
    ] {
        let message = err(&text, &codec);
        assert!(message.chars().count() < 400, "{}", message.len());
        assert!(!message.contains(&"x".repeat(QUOTE_CHARS + 1)), "{message}");
    }
    // `Map[string, M]` for the map type `M` itself.
    let mut b = Build::default();
    let string = b.add(Shape::Str);
    let root = b.add(Shape::Bool);
    b.shapes[root] = Shape::Map {
        key: string,
        value: root,
    };
    let nested = b.codec(root);
    let mut text = String::new();
    for _ in 0..200 {
        text.push_str(&format!("{{\"{}\": ", "k".repeat(50)));
    }
    text.push('1');
    let message = err(&text, &nested);
    assert!(message.chars().count() < 400, "{message}");
    assert!(message.starts_with("$.kkkk"), "{message}");
    assert!(message.contains('…'), "{message}");
    // Control characters of the document never reach the message.
    let message = err("{\"a\\u0007\\u001b[31m\": 1}", &entry());
    assert!(!message.chars().any(char::is_control), "{message:?}");
}

/// `struct Node { kids: [Node] }`: a type that holds itself.
fn node() -> Codec {
    let mut b = Build::default();
    let node = b.add(Shape::Bool);
    let kids = b.add(Shape::Array(node));
    b.shapes[node] = Shape::Struct(Build::record("Node", vec![Build::field("kids", kids)]));
    b.codec(node)
}

#[test]
fn nesting_is_bounded_and_work_is_linear() {
    // On the stack a program runs on: a test thread's is small.
    crate::on_compiler_stack(nesting_and_work);
}

fn nesting_and_work() {
    let codec = node();
    let nest = |levels: usize| {
        let mut text = String::new();
        for _ in 0..levels {
            text.push_str("{\"kids\":[");
        }
        for _ in 0..levels {
            text.push_str("]}");
        }
        text
    };
    // Each `Node` with a kid is two levels: its object and its array.
    assert!(decode(&nest(MAX_NESTING as usize / 2), &codec).is_ok());
    let message = err(&nest(MAX_NESTING as usize / 2 + 1), &codec);
    assert!(
        message.contains("arrays and objects are nested more than 1000 levels deep"),
        "{message}"
    );
    // A million levels are refused at level 1001, not by the stack.
    let message = err(&"{\"kids\":[".repeat(1_000_000), &codec);
    assert!(message.contains("nested more than 1000"), "{message}");
    let ints = {
        let mut b = Build::default();
        let int = b.add(Shape::Int);
        let root = b.add(Shape::Array(int));
        b.codec(root)
    };
    let message = err(&"[".repeat(1_000_000), &ints);
    assert_eq!(
        message,
        "$[0]: expected an int, found an array (line 1, column 2)"
    );

    // A number of 10,000 digits is refused whatever it is read as.
    let digits = "7".repeat(10_000);
    for shape in [Shape::Int, Shape::Float, Shape::Decimal] {
        for text in [
            digits.clone(),
            format!("0.{digits}"),
            format!("1e{digits}"),
            format!("\"{digits}\""),
        ] {
            let codec = scalar(shape.clone());
            let message = err(&text, &codec);
            assert!(message.chars().count() < 400, "{message}");
        }
    }
    assert_eq!(
        err(&"1".repeat(MAX_NUMBER_CHARS + 1), &scalar(Shape::Float)),
        "$: a number of more than 1000 characters (line 1, column 1)"
    );
    assert!(decode(&"1".repeat(400), &scalar(Shape::Float)).is_err());
    assert!(decode(&format!("0.{}", "1".repeat(900)), &scalar(Shape::Float)).is_ok());

    // 300,000 keys: finding a repeated key is not a scan of the others.
    let mut b = Build::default();
    let int = b.add(Shape::Int);
    let string = b.add(Shape::Str);
    let root = b.add(Shape::Map {
        key: string,
        value: int,
    });
    let map = b.codec(root);
    let mut text = String::from("{");
    for i in 0..300_000 {
        text.push_str(&format!("\"k{i}\":{i},"));
    }
    let Ok(Tree::Map(entries)) = decode(&format!("{text}\"last\":0}}"), &map) else {
        panic!()
    };
    assert_eq!(entries.len(), 300_001);
    let message = err(&format!("{text}\"k7\":0}}"), &map);
    assert!(
        message.starts_with("$: the key \"k7\" is written twice"),
        "{message}"
    );
    // And a set of 300,000 values.
    let mut b = Build::default();
    let int = b.add(Shape::Int);
    let root = b.add(Shape::Set(int));
    let set = b.codec(root);
    let numbers: Vec<String> = (0..300_000).map(|i| i.to_string()).collect();
    assert!(decode(&format!("[{}]", numbers.join(",")), &set).is_ok());
    assert!(decode(&format!("[{},5]", numbers.join(",")), &set).is_err());
}

#[test]
fn encoding_is_one_fixed_text() {
    let codec = entry();
    let tree = Tree::Struct(vec![
        Tree::Int(-7),
        Tree::Date(Date::from_ymd(2026, 1, 5).unwrap()),
        Tree::List(vec![Tree::Struct(vec![
            Tree::Str("a \"b\"\\\n\u{1}é😀".into()),
            Tree::Money(Money::new(dec("5"), "USD").unwrap()),
            Tree::None,
        ])]),
        Tree::Decimal(dec("0.190")),
        Tree::Bool(true),
    ]);
    assert_eq!(
        encode(&tree, &codec, Decimals::Strings).unwrap(),
        r#"{"id":-7,"date":"2026-01-05","lines":[{"account":"a \"b\"\\\n\u0001é😀","amount":{"amount":"5.00","currency":"USD"},"note":null}],"rate":"0.190","posted":true}"#
    );
    assert_eq!(
        encode(&tree, &codec, Decimals::Numbers).unwrap(),
        r#"{"id":-7,"date":"2026-01-05","lines":[{"account":"a \"b\"\\\n\u0001é😀","amount":{"amount":5.00,"currency":"USD"},"note":null}],"rate":0.190,"posted":true}"#
    );
    let shape = shape_enum();
    for (tree, text) in [
        (Tree::Variant(0, Vec::new()), r#""Empty""#),
        (
            Tree::Variant(1, vec![Tree::Int(2)]),
            r#"{"Circle":{"radius":2}}"#,
        ),
        (
            Tree::Variant(2, vec![Tree::Int(2), Tree::Int(3)]),
            r#"{"Rect":{"w":2,"h":3}}"#,
        ),
    ] {
        assert_eq!(encode(&tree, &shape, Decimals::Strings).unwrap(), text);
        assert_eq!(decode(text, &shape), Ok(tree));
    }
    for (x, text) in [
        (1.5, "1.5"),
        (100.0, "100.0"),
        (-0.0, "-0.0"),
        (1e300, "1e300"),
        (0.1 + 0.2, "0.30000000000000004"),
        (5e-324, "5e-324"),
        (f64::MAX, "1.7976931348623157e308"),
    ] {
        let codec = scalar(Shape::Float);
        assert_eq!(
            encode(&Tree::Float(x), &codec, Decimals::Strings).unwrap(),
            text
        );
        assert_eq!(decode(text, &codec), Ok(Tree::Float(x)));
    }
    // A value that is not of the type, or not a number at all, is never
    // written.
    assert_eq!(
        encode(&Tree::Int(1), &scalar(Shape::Str), Decimals::Strings),
        Err(EncodeError::WrongShape)
    );
    assert_eq!(
        encode(
            &Tree::Float(f64::NAN),
            &scalar(Shape::Float),
            Decimals::Strings
        ),
        Err(EncodeError::WrongShape)
    );
    assert_eq!(
        encode(
            &Tree::Money(Money::new(dec("1"), "USD").unwrap()),
            &scalar(Shape::Money(Some("EUR"))),
            Decimals::Strings
        ),
        Err(EncodeError::WrongShape)
    );
}

#[test]
fn a_value_too_deep_to_read_back_is_not_written() {
    crate::on_compiler_stack(too_deep_to_write);
}

fn too_deep_to_write() {
    let codec = node();
    let nest = |levels: usize| {
        let mut tree = Tree::Struct(vec![Tree::List(Vec::new())]);
        for _ in 1..levels {
            tree = Tree::Struct(vec![Tree::List(vec![tree])]);
        }
        tree
    };
    let deepest = nest(MAX_NESTING as usize / 2);
    let text = encode(&deepest, &codec, Decimals::Strings).unwrap();
    assert_eq!(decode(&text, &codec), Ok(deepest));
    assert_eq!(
        encode(
            &nest(MAX_NESTING as usize / 2 + 1),
            &codec,
            Decimals::Strings
        ),
        Err(EncodeError::TooDeep)
    );
}

// ---------------------------------------------------------------------
// Generated types and values
// ---------------------------------------------------------------------

/// SplitMix64: a fixed seed, so every run makes the same cases.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    fn chance(&mut self, one_in: usize) -> bool {
        self.below(one_in) == 0
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }

    fn text(&mut self) -> String {
        const CHARS: &[char] = &[
            'a',
            'b',
            'Z',
            '0',
            '9',
            ' ',
            '"',
            '\\',
            '/',
            '\n',
            '\t',
            '\r',
            '\0',
            '\u{1}',
            '\u{1f}',
            '\u{7f}',
            'é',
            'ß',
            '€',
            '😀',
            '\u{2028}',
            '\u{feff}',
            '{',
            '}',
            '[',
            ']',
            ':',
            ',',
            '.',
            '-',
            'e',
            '_',
            '\u{10ffff}',
            '\u{d7ff}',
            '\u{e000}',
        ];
        let len = self.below(8);
        (0..len).map(|_| *self.pick(CHARS)).collect()
    }

    fn int(&mut self) -> i64 {
        match self.below(6) {
            0 => *self.pick(&[0, 1, -1, i64::MAX, i64::MIN, 1 << 53, -(1 << 53) - 1]),
            1 => self.next() as i64,
            _ => (self.next() % 2001) as i64 - 1000,
        }
    }

    fn float(&mut self) -> f64 {
        loop {
            let x = match self.below(4) {
                0 => *self.pick(&[0.0, -0.0, 1.0, 0.1, f64::MAX, f64::MIN_POSITIVE, 5e-324]),
                1 => f64::from_bits(self.next()),
                _ => (self.int() as f64) / 100.0,
            };
            if x.is_finite() {
                return x;
            }
        }
    }

    fn dec(&mut self) -> Dec {
        let coeff = match self.below(5) {
            0 => *self.pick(&[0, 1, -1, i128::MAX, -i128::MAX, i128::MIN + 1]),
            1 => ((self.next() as u128) << 64 | self.next() as u128) as i128,
            _ => i128::from(self.int()),
        };
        let coeff = if coeff == i128::MIN { 0 } else { coeff };
        Dec {
            coeff,
            scale: self.below(MAX_SCALE as usize + 1) as u32,
        }
    }

    fn money(&mut self, code: Option<&'static str>) -> Money {
        let currency = match code {
            Some(code) => find_currency(code).unwrap(),
            None => self.pick(CURRENCIES),
        };
        let units = match self.below(4) {
            0 => 0,
            1 => i128::from(self.next() as i64),
            _ => i128::from(self.int()),
        };
        Money::new(
            Dec {
                coeff: units,
                scale: currency.places,
            },
            currency.code,
        )
        .unwrap()
    }

    fn date(&mut self) -> Date {
        Date::from_ordinal(1 + self.below(3_652_059) as i64).unwrap()
    }

    fn name(&mut self) -> String {
        if self.chance(6) {
            self.text()
        } else {
            let len = 1 + self.below(6);
            (0..len)
                .map(|_| *self.pick(&['a', 'b', 'c', 'x', 'y', '_', 'N']))
                .collect()
        }
    }

    /// Distinct names.
    fn names(&mut self, count: usize) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        while names.len() < count {
            let name = self.name();
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    fn fields(&mut self, b: &mut Build, depth: u32) -> Vec<Field> {
        let count = self.below(4);
        self.names(count)
            .into_iter()
            .map(|name| Field {
                name,
                shape: self.shape(b, depth + 1),
                default: None,
            })
            .collect()
    }

    /// A random type.
    fn shape(&mut self, b: &mut Build, depth: u32) -> usize {
        let scalars = 8;
        let kind = if depth >= 4 {
            self.below(scalars)
        } else {
            self.below(scalars + 8)
        };
        let shape = match kind {
            0 => Shape::Int,
            1 => Shape::Float,
            2 => Shape::Decimal,
            3 => Shape::Money(None),
            4 => Shape::Money(Some(self.pick(CURRENCIES).code)),
            5 => Shape::Date,
            6 => Shape::Str,
            7 => Shape::Bool,
            8 => Shape::Array(self.shape(b, depth + 1)),
            9 => {
                let elem = match self.below(3) {
                    0 => Shape::Int,
                    1 => Shape::Str,
                    _ => Shape::Date,
                };
                Shape::Set(b.add(elem))
            }
            10 => {
                let count = 2 + self.below(3);
                Shape::Tuple((0..count).map(|_| self.shape(b, depth + 1)).collect())
            }
            11 => {
                let key = if self.chance(3) {
                    Shape::Date
                } else {
                    Shape::Str
                };
                Shape::Map {
                    key: b.add(key),
                    value: self.shape(b, depth + 1),
                }
            }
            12 => {
                // An `Option` never holds an `Option` itself.
                let mut inner = self.shape(b, depth + 1);
                while matches!(b.shapes[inner], Shape::Option(_)) {
                    inner = self.shape(b, depth + 1);
                }
                Shape::Option(inner)
            }
            13 | 14 => {
                let fields = self.fields(b, depth);
                Shape::Struct(Build::record("S", fields))
            }
            _ => {
                let count = 1 + self.below(4);
                let variants: Vec<Record> = self
                    .names(count)
                    .into_iter()
                    .map(|name| {
                        let fields = if self.chance(2) {
                            Vec::new()
                        } else {
                            self.fields(b, depth)
                        };
                        Record::new(format!("E.{name}"), name, fields)
                    })
                    .collect();
                let by_name = variants
                    .iter()
                    .enumerate()
                    .map(|(i, v)| (v.display.clone(), i))
                    .collect();
                Shape::Enum {
                    ty: "E".into(),
                    display: "E".into(),
                    variants,
                    by_name,
                }
            }
        };
        b.add(shape)
    }

    /// A random value of a shape.
    fn tree(&mut self, codec: &Codec, shape: usize) -> Tree {
        match &codec.shapes[shape] {
            Shape::Int => Tree::Int(self.int()),
            Shape::Float => Tree::Float(self.float()),
            Shape::Decimal => Tree::Decimal(self.dec()),
            Shape::Money(code) => Tree::Money(self.money(*code)),
            Shape::Date => Tree::Date(self.date()),
            Shape::Str => Tree::Str(self.text()),
            Shape::Bool => Tree::Bool(self.chance(2)),
            Shape::Array(elem) => {
                let len = self.below(4);
                Tree::List((0..len).map(|_| self.tree(codec, *elem)).collect())
            }
            Shape::Set(elem) => {
                let len = self.below(4);
                Tree::Set((0..len).map(|_| self.key(codec, *elem)).collect())
            }
            Shape::Tuple(parts) => Tree::List(parts.iter().map(|p| self.tree(codec, *p)).collect()),
            Shape::Map { key, value } => {
                let len = self.below(4);
                Tree::Map(
                    (0..len)
                        .map(|_| (self.key(codec, *key), self.tree(codec, *value)))
                        .collect(),
                )
            }
            // The generated types hold no secret: a secret is not written.
            Shape::Secret(inner) => Tree::Secret(Box::new(self.tree(codec, *inner))),
            Shape::Option(inner) => {
                if self.chance(3) {
                    Tree::None
                } else {
                    Tree::Some(Box::new(self.tree(codec, *inner)))
                }
            }
            Shape::Struct(record) => Tree::Struct(
                record
                    .fields
                    .iter()
                    .map(|f| self.tree(codec, f.shape))
                    .collect(),
            ),
            Shape::Enum { variants, .. } => {
                let index = self.below(variants.len());
                Tree::Variant(
                    index,
                    variants[index]
                        .fields
                        .iter()
                        .map(|f| self.tree(codec, f.shape))
                        .collect(),
                )
            }
        }
    }

    fn key(&mut self, codec: &Codec, shape: usize) -> Key {
        match &codec.shapes[shape] {
            Shape::Int => Key::Int(self.int()),
            Shape::Date => Key::Date(self.date()),
            _ => Key::Str(self.text()),
        }
    }

    fn codec(&mut self) -> Codec {
        let mut b = Build::default();
        let root = self.shape(&mut b, 0);
        b.codec(root)
    }
}

/// `to_json` then `from_json` gives the value back, for every type and
/// value: 3,000 generated types, 20 values of each, both ways of writing
/// decimals. The trees compare coefficient and scale of a `decimal`, so
/// `1.50` does not come back as `1.5`.
#[test]
fn what_is_written_reads_back_as_the_same_value() {
    let mut rng = Rng(78);
    let mut values = 0;
    for _ in 0..3000 {
        let codec = rng.codec();
        for _ in 0..20 {
            let tree = rng.tree(&codec, codec.root);
            for decimals in [Decimals::Strings, Decimals::Numbers] {
                let text = encode(&tree, &codec, decimals).unwrap();
                let back = decode(&text, &codec);
                assert_eq!(back.as_ref(), Ok(&tree), "{text}\n{codec:?}");
                // One text for one value: written again, it is the same.
                assert_eq!(encode(&back.unwrap(), &codec, decimals).unwrap(), text);
                assert!(!text.contains(['\n', '\r']), "{text:?}");
            }
            values += 1;
        }
    }
    assert_eq!(values, 60_000);
}

/// A float that is not a negative zero reads back bit for bit.
#[test]
fn floats_read_back_bit_for_bit() {
    let mut rng = Rng(7);
    let codec = scalar(Shape::Float);
    for _ in 0..50_000 {
        let x = rng.float();
        let text = encode(&Tree::Float(x), &codec, Decimals::Strings).unwrap();
        let Ok(Tree::Float(back)) = decode(&text, &codec) else {
            panic!("{text}")
        };
        assert_eq!(back.to_bits(), x.to_bits(), "{text}");
    }
}

/// The decoder never panics, on any text: random bytes, random JSON-like
/// text, and valid documents with a few characters changed. A damaged
/// document that is still read is a value of the type: it is written and
/// read back as itself.
#[test]
fn no_input_makes_the_decoder_panic() {
    const ALPHABET: &[&str] = &[
        "{",
        "}",
        "[",
        "]",
        ":",
        ",",
        "\"",
        "\\",
        " ",
        "\n",
        "0",
        "1",
        "9",
        "-",
        "+",
        ".",
        "e",
        "E",
        "true",
        "false",
        "null",
        "\"amount\"",
        "\"currency\"",
        "\"EUR\"",
        "\\u",
        "d83d",
        "\\ud83d",
        "\\ude00",
        "a",
        "é",
        "😀",
        "\u{0}",
        "\t",
        "/",
        "*",
        "'",
        "NaN",
        "Infinity",
        "00",
        "1e5",
        "1.5",
        "\"2026-12-15\"",
        "\"19.99\"",
    ];
    let mut rng = Rng(2026);
    let mut codecs: Vec<Codec> = (0..40).map(|_| rng.codec()).collect();
    codecs.extend([entry(), shape_enum()]);
    // A type that holds itself has no random value of a bounded size: it
    // only reads text.
    let mut reading = codecs.clone();
    reading.push(node());
    let (mut cases, mut read) = (0u32, 0u32);
    let mut run = |text: &str, codec: &Codec| {
        cases += 1;
        if let Ok(tree) = decode(text, codec) {
            read += 1;
            for decimals in [Decimals::Strings, Decimals::Numbers] {
                let written = encode(&tree, codec, decimals).unwrap();
                assert_eq!(decode(&written, codec).as_ref(), Ok(&tree), "{text:?}");
            }
        }
    };
    // Random bytes, as the text they are when they are text at all.
    for _ in 0..20_000 {
        let len = rng.below(40);
        let bytes: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        let text = String::from_utf8_lossy(&bytes);
        run(&text, rng.pick(&reading));
    }
    // Random pieces of JSON.
    for _ in 0..40_000 {
        let len = rng.below(30);
        let text: String = (0..len).map(|_| *rng.pick(ALPHABET)).collect();
        run(&text, rng.pick(&reading));
    }
    // Valid documents, damaged.
    for _ in 0..3000 {
        let codec = rng.pick(&codecs).clone();
        let tree = rng.tree(&codec, codec.root);
        let decimals = if rng.chance(2) {
            Decimals::Strings
        } else {
            Decimals::Numbers
        };
        let text = encode(&tree, &codec, decimals).unwrap();
        let chars: Vec<char> = text.chars().collect();
        for _ in 0..20 {
            let mut damaged = chars.clone();
            for _ in 0..1 + rng.below(3) {
                let at = rng.below(damaged.len() + 1);
                match rng.below(4) {
                    0 if at < damaged.len() => {
                        damaged.remove(at);
                    }
                    1 if at < damaged.len() => {
                        let other = rng.below(damaged.len());
                        damaged.swap(at, other);
                    }
                    2 if at < damaged.len() => {
                        damaged.truncate(at);
                    }
                    _ => {
                        let piece: Vec<char> = rng.pick(ALPHABET).chars().collect();
                        damaged.splice(at..at, piece);
                    }
                }
            }
            let damaged: String = damaged.into_iter().collect();
            run(&damaged, &codec);
        }
    }
    assert_eq!(cases, 120_000);
    // Some damage leaves a document of the type: those were checked too.
    assert!(read > 1000, "{read}");
}

#[test]
fn what_a_message_shows_of_a_string_is_the_string() {
    // v0.77 review: the escapes of the string that was found are decoded,
    // so `"\u0031\u0032"` reads `"12"`, not `""`.
    let int = scalar(Shape::Int);
    for (text, expected) in [
        (
            r#""\u0031\u0032""#,
            "$: expected an int, found the string \"12\" (line 1, column 1)",
        ),
        (
            r#""12\u00e9""#,
            "$: expected an int, found the string \"12é\" (line 1, column 1)",
        ),
        (
            r#""\nabc""#,
            "$: expected an int, found the string \"?abc\" (line 1, column 1)",
        ),
        (
            r#""\"q\"""#,
            "$: expected an int, found the string \"\"q\"\" (line 1, column 1)",
        ),
        // A string that is no string is shown as far as it is one, with
        // a mark where it was cut.
        (
            r#""ab\x""#,
            "$: expected an int, found the string \"ab… (line 1, column 1)",
        ),
        (
            r#""ab"#,
            "$: expected an int, found the string \"ab… (line 1, column 1)",
        ),
        (
            r#""\ud83d""#,
            "$: expected an int, found the string \"… (line 1, column 1)",
        ),
    ] {
        assert_eq!(err(text, &int), expected, "{text}");
    }
}

#[test]
fn a_message_shows_no_character_that_hides_or_reorders_text() {
    // v0.77 review: format characters, the bidirectional overrides and
    // the zero-width ones among them, are shown as `?` like control
    // characters, wherever a piece of the document is quoted.
    let hidden = [
        '\u{202e}',
        '\u{202d}',
        '\u{2066}',
        '\u{2069}',
        '\u{200b}',
        '\u{200e}',
        '\u{200f}',
        '\u{feff}',
        '\u{2028}',
        '\u{2029}',
        '\u{ad}',
        '\u{61c}',
        '\u{2060}',
        '\u{e0001}',
        '\u{e0041}',
        '\u{fff9}',
        '\u{180e}',
        '\u{7}',
        '\u{1b}',
        '\u{85}',
    ];
    let codec = entry();
    for c in hidden {
        for text in [
            // An unknown key, a string where a number belongs, a key of
            // a path, bare text.
            format!("{{\"a{c}b\": 1}}"),
            ENTRY.replace("\"id\": 7", &format!("\"id\": \"x{c}y\"")),
            ENTRY.replace("0.19", &format!("0.19, \"rate\": \"{c}\"")),
            format!("{c}"),
            format!("tru{c}e"),
        ] {
            let message = err(&text, &codec);
            assert!(
                !message.chars().any(|m| m == c || m.is_control()),
                "U+{:04X} in {message:?}",
                c as u32
            );
        }
        let mut b = Build::default();
        let int = b.add(Shape::Int);
        let string = b.add(Shape::Str);
        let root = b.add(Shape::Map {
            key: string,
            value: int,
        });
        let message = err(&format!("{{\"k{c}\": true}}"), &b.codec(root));
        assert!(!message.contains(c), "U+{:04X} in {message:?}", c as u32);
        // (A control character below U+0020 is no part of a JSON string
        // as it is, and is refused before it is a key.)
        if c as u32 >= 0x20 {
            assert!(
                message.starts_with("$[\"k?\"]: expected an int"),
                "{message}"
            );
        }
    }
    // The byte order mark is named in words.
    assert_eq!(
        err("\u{feff}1", &scalar(Shape::Int)),
        "$: expected an int, found a byte order mark (U+FEFF), which JSON does not allow (line 1, column 1)"
    );
    assert_eq!(
        err("1\u{202e}", &scalar(Shape::Int)),
        "$: unexpected text after the JSON value: found the character U+202E. A document is one value (line 1, column 2)"
    );
}

#[test]
fn a_number_that_is_not_zero_does_not_become_zero() {
    // v0.77 review: a float too small to hold is refused like one too
    // large; it was read as 0.0.
    let float = scalar(Shape::Float);
    for text in ["1e-400", "-1e-400", "0.1e-999", "4e-325", "123456789e-400"] {
        assert_eq!(
            err(text, &float),
            format!("$: the number {text} is too small for a float: it would become 0 (line 1, column 1)")
        );
    }
    // Zero written any way is zero, and the smallest float is a float.
    for (text, value) in [
        ("0", 0.0),
        ("-0", -0.0),
        ("0.000", 0.0),
        ("0e-400", 0.0),
        ("-0.0E+999", -0.0),
        ("5e-324", 5e-324),
        ("4.9e-324", 5e-324),
        ("3e-324", 5e-324),
    ] {
        assert_eq!(decode(text, &float), Ok(Tree::Float(value)), "{text}");
    }
}

/// `struct Account { owner: string, iban: secret[string], pin: secret[int],
/// limit: Option[secret[decimal]] }`.
fn account() -> Codec {
    let mut b = Build::default();
    let string = b.add(Shape::Str);
    let int = b.add(Shape::Int);
    let decimal = b.add(Shape::Decimal);
    let iban = b.add(Shape::Secret(string));
    let pin = b.add(Shape::Secret(int));
    let amount = b.add(Shape::Secret(decimal));
    let limit = b.add(Shape::Option(amount));
    let root = b.structure(
        "Account",
        vec![
            Build::field("owner", string),
            Build::field("iban", iban),
            Build::field("pin", pin),
            Build::field("limit", limit),
        ],
    );
    b.codec(root)
}

#[test]
fn a_secret_is_read_as_its_plain_type_and_never_quoted_or_written() {
    let codec = account();
    let good =
        r#"{"owner": "ada", "iban": "DE89370400440532013000", "pin": 4711, "limit": "500.00"}"#;
    assert_eq!(
        decode(good, &codec),
        Ok(Tree::Struct(vec![
            Tree::Str("ada".into()),
            Tree::Secret(Box::new(Tree::Str("DE89370400440532013000".into()))),
            Tree::Secret(Box::new(Tree::Int(4711))),
            Tree::Some(Box::new(Tree::Secret(Box::new(Tree::Decimal(dec(
                "500.00"
            )))))),
        ]))
    );
    // Whatever is wrong inside a secret, the error says where the secret
    // stands and what it should be, and shows nothing of the document
    // there: not the value, not a piece of it, not a key or a path
    // inside it.
    for (text, expected) in [
        (
            good.replace("\"DE89370400440532013000\"", "370400440532013000"),
            "$.iban: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 26)",
        ),
        (
            good.replace("4711", "\"4711-SECRET\""),
            "$.pin: expected an int, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 59)",
        ),
        (
            good.replace("4711", "47.11"),
            "$.pin: expected an int, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 59)",
        ),
        (
            good.replace("\"500.00\"", "\"500.SECRET\""),
            "$.limit: expected a decimal (a number, or a string such as \"19.99\") or null, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 74)",
        ),
        (
            good.replace("\"DE89370400440532013000\"", "\"DE89\\x3704\""),
            "$.iban: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 26)",
        ),
        (
            good.replace("\"DE89370400440532013000\"", "{\"SECRETKEY\": [1, {\"deep\": true}]}"),
            "$.iban: expected a string, found <secret>: this value is read as a secret, and nothing of it is shown (line 1, column 26)",
        ),
    ] {
        let message = err(&text, &codec);
        assert_eq!(message, expected, "{text}");
        for part in ["3704", "4711", "47.11", "SECRET", "deep", "500"] {
            assert!(!message.contains(part), "{message}");
        }
    }
    // A decoded secret is never written: the checker refuses the type,
    // and the writer refuses the value.
    let tree = decode(good, &codec).unwrap();
    assert_eq!(
        encode(&tree, &codec, Decimals::Strings),
        Err(EncodeError::WrongShape)
    );
    assert_eq!(
        encode(
            &Tree::Secret(Box::new(Tree::Int(1))),
            &scalar(Shape::Int),
            Decimals::Numbers
        ),
        Err(EncodeError::WrongShape)
    );
}

#[test]
fn only_the_defaults_a_document_leaves_out_are_used() {
    let codec = entry();
    let with = decode(&ENTRY.replace("0.19", "0.19, \"posted\": true"), &codec).unwrap();
    assert_eq!(defaults_used(&with, 1), [false]);
    let without = decode(ENTRY, &codec).unwrap();
    assert_eq!(defaults_used(&without, 1), [true]);
}
