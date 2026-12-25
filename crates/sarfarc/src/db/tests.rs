//! Grants: what a command line may say, and what no message repeats.

use super::*;

fn grant(text: &str) -> Result<Database, String> {
    Database::parse(text, false)
}

#[test]
fn a_grant_names_a_server_a_user_and_a_database() {
    let shop = grant("shop=postgres://ann@localhost/shop_db").unwrap();
    assert_eq!((shop.name.as_str(), shop.user.as_str()), ("shop", "ann"));
    assert_eq!(shop.database, "shop_db");
    let tcp = |host: &str, port| Place::Tcp {
        host: host.to_string(),
        port,
    };
    assert_eq!(shop.place, tcp("localhost", 5432));
    let six = grant("s=postgresql://a@[::1]:6000/d").unwrap();
    assert_eq!(six.place, tcp("::1", 6000));
    let escaped = grant("s=postgres://a%40b@127.0.0.1/my%20db?password_env=PW").unwrap();
    assert_eq!(
        (escaped.user.as_str(), escaped.database.as_str()),
        ("a@b", "my db")
    );
    assert_eq!(escaped.password, Some(PasswordFrom::Env("PW".into())));
    let file = grant("s=postgres://a@h/d?password_file=/run/pw").unwrap();
    assert_eq!(file.password, Some(PasswordFrom::File("/run/pw".into())));
}

#[cfg(unix)]
#[test]
fn a_grant_may_name_a_unix_socket() {
    let shop = grant("shop=postgres://ann@:5433/shop?host=/var/run/postgresql").unwrap();
    assert_eq!(
        shop.place,
        Place::Unix {
            dir: "/var/run/postgresql".into(),
            port: 5433
        }
    );
}

#[test]
fn what_is_not_a_grant_is_refused_without_repeating_it() {
    for text in [
        "",
        "shop",
        "shop=",
        "9=postgres://a@h/hunter2",
        "sh-op=postgres://a@h/hunter2",
        "shop=mysql://a@h/hunter2",
        "shop=postgres://h/hunter2",
        "shop=postgres://a@h",
        "shop=postgres://a@h/",
        "shop=postgres://@h/hunter2",
        "shop=postgres://a@/hunter2",
        "shop=postgres://a@h:0/hunter2",
        "shop=postgres://a@h:+1/hunter2",
        "shop=postgres://a@h:70000/hunter2",
        "shop=postgres://a@[::1/hunter2",
        "shop=postgres://a@[1.2.3.4]/hunter2",
        "shop=postgres://a@[::1]x/hunter2",
        "shop=postgres://a:hunter2@h/d",
        "shop=postgres://a@h/hunter2%zz",
        "shop=postgres://a@h/hunter2%00",
        "shop=postgres://a@h/d?password=hunter2",
        "shop=postgres://a@h/d?sslmode=hunter2",
        "shop=postgres://a@h/d?password_env=hunter2%3D",
        "shop=postgres://a@h/d?password_file=hunter2&password_env=B",
        "shop=postgres://a@h/hunter2 x",
        "shop=postgres://a@h/hunter2#x",
        "shop=postgres://a@h,hunter2/d",
    ] {
        let why = grant(text).unwrap_err();
        assert!(!why.contains("hunter2"), "{text}: {why}");
    }
}

#[test]
fn only_this_machine_is_reached_in_plain_text() {
    let check = |host: &str, plain: &[&str]| {
        let mut databases = Databases {
            plain_hosts: plain.iter().map(|s| s.to_string()).collect(),
            ..Databases::default()
        };
        databases
            .grant(
                "--allow-db-read",
                &format!("s=postgres://a@{host}/d"),
                false,
            )
            .unwrap();
        databases.check_hosts()
    };
    for host in [
        "localhost",
        "127.0.0.1",
        "127.9.9.9",
        "[::1]",
        "[::ffff:127.0.0.1]",
    ] {
        assert_eq!(check(host, &[]), Ok(()), "{host}");
    }
    for host in [
        "db.internal",
        "10.0.0.1",
        "0.0.0.0",
        "[::]",
        "localhost.evil.example",
    ] {
        let why = check(host, &[]).unwrap_err();
        assert!(
            why.contains("no TLS") && why.contains("--db-plain-host"),
            "{why}"
        );
    }
    assert_eq!(check("db.internal", &["DB.internal"]), Ok(()));
    assert!(check("db.internal", &["internal"]).is_err());
}

#[test]
fn a_name_is_granted_once() {
    let mut databases = Databases::default();
    let url = "s=postgres://a@localhost/d";
    databases.grant("--allow-db-read", url, false).unwrap();
    assert!(databases.grant("--allow-db-write", url, true).is_err());
}

#[test]
fn a_password_is_read_from_where_the_grant_says_and_never_printed() {
    let dir = std::env::temp_dir().join(format!("sarfar-db-pw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("pw");
    let with = |text: &[u8]| {
        std::fs::write(&file, text).unwrap();
        let mut databases = Databases::default();
        let url = format!(
            "s=postgres://a@localhost/d?password_file={}",
            file.display()
        );
        databases.grant("--allow-db-read", &url.replace(' ', "%20"), false)?;
        databases.prepare()?;
        Ok::<_, String>(databases)
    };
    let read = with(b"correct horse\n").unwrap();
    assert_eq!(read.granted[0].secret().unwrap().0, "correct horse");
    assert!(!format!("{read:?}").contains("horse"), "{read:?}");
    for bad in [&b""[..], b"\n", "grün".as_bytes(), b"a\tb", b"\xff\xfe"] {
        assert!(with(bad).is_err(), "{bad:?}");
    }
    // The file is given to nobody, and neither is any other that holds the
    // password, unless that is as short as a word.
    let copy = dir.join("copy.txt");
    std::fs::write(&copy, "say: correct horse battery!").unwrap();
    with(b"correct horse\n").unwrap();
    assert_eq!(crate::paths::withheld(&file), Some(Withheld::Password));
    assert!(crate::paths::read_text(&copy).is_ok());
    with(b"correct horse battery\n").unwrap();
    assert!(crate::paths::read_text(&copy).is_err());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_password_that_cannot_be_read_leaves_no_other_in_sight() {
    let dir = std::env::temp_dir().join(format!("sarfar-db-pws-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut databases = Databases::default();
    for name in ["gone", "there"] {
        let url = format!(
            "{name}=postgres://a@localhost/d?password_file={}",
            dir.join(name).display()
        );
        databases
            .grant("--allow-db-read", &url.replace(' ', "%20"), false)
            .unwrap();
    }
    let there = dir.join("there");
    std::fs::write(&there, "short").unwrap();
    let why = databases.prepare().unwrap_err();
    assert!(why.contains("the database `gone`"), "{why}");
    assert!(databases.granted[0].secret().is_none());
    assert_eq!(databases.granted[1].secret().unwrap().0, "short");
    assert_eq!(crate::paths::withheld(&there), Some(Withheld::Password));
    std::fs::remove_dir_all(&dir).unwrap();
}
