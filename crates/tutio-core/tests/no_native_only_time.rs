//! The core also runs in a browser (wasm32), where `std::time::Instant::now()` and
//! `SystemTime::now()` compile but trap, and tokio's timers have no reactor. The wasm build
//! can't catch the first, so this does: outside unit tests, the core takes its clocks and
//! timers from `rt` (and the wall clock from `clock`), and names only `Duration` from
//! `std::time`. A browser's fetch also has no client-wide time limit: every request the core
//! sends names one (`rt::Limited` or its own `timeout`).

use std::path::{Path, PathBuf};

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// A file's code without its unit tests (they run on native only) and without comments.
fn code(path: &Path) -> String {
    let text = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    let before_tests = text.split("#[cfg(test)]\nmod tests").next().unwrap();
    before_tests
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The names a `std::time::…` path brings in (`std::time::{Duration, Instant}` → both).
fn std_time_names(code: &str) -> Vec<String> {
    let mut names = Vec::new();
    for (i, _) in code.match_indices("std::time::") {
        let rest = &code[i + "std::time::".len()..];
        let list = match rest.strip_prefix('{') {
            Some(inner) => &inner[..inner.find('}').unwrap_or(inner.len())],
            None => {
                let end = rest
                    .find(|c: char| !(c.is_alphanumeric() || c == '_' || c == '*'))
                    .unwrap_or(rest.len());
                &rest[..end]
            }
        };
        names.extend(
            list.split(',')
                .map(|n| n.trim().to_owned())
                .filter(|n| !n.is_empty()),
        );
    }
    names
}

/// A module's unit tests kept in files of their own (`trackers/tests.rs`, `for_you/tests/…`) run
/// on native only, like the inline ones `code` leaves out.
fn is_tests(file: &Path, src: &Path) -> bool {
    file.strip_prefix(src)
        .unwrap()
        .iter()
        .any(|part| part == "tests" || part == "tests.rs")
}

#[test]
fn clocks_and_timers_come_from_rt() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    assert!(files.len() > 20, "found the core's sources");
    let mut wrong = Vec::new();
    for file in files {
        if is_tests(&file, &src) {
            continue;
        }
        let code = code(&file);
        let name = file.strip_prefix(&src).unwrap().display().to_string();
        for n in std_time_names(&code) {
            if n != "Duration" {
                wrong.push(format!(
                    "{name}: std::time::{n} (use crate::rt or crate::clock)"
                ));
            }
        }
        if code.contains("tokio::") && !name.ends_with("rt.rs") {
            wrong.push(format!("{name}: tokio (use crate::rt)"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The `.send()` calls in `code` whose request chain (the lines back to the statement's start)
/// sets no time limit: neither `.limited()` nor `.timeout(`.
fn unlimited_sends(code: &str) -> Vec<usize> {
    let lines: Vec<&str> = code.lines().collect();
    let mut found = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        if !line.contains(".send()") {
            continue;
        }
        let mut chain = String::new();
        for back in lines[..=i].iter().rev() {
            chain.insert_str(0, back);
            let t = back.trim_start();
            if t.starts_with("let ") || t.starts_with("async fn") || t.ends_with('{') {
                break;
            }
        }
        if !chain.contains(".limited()") && !chain.contains(".timeout(") {
            found.push(i + 1);
        }
    }
    found
}

#[test]
fn every_request_has_a_time_limit() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    let mut wrong = Vec::new();
    for file in files {
        if is_tests(&file, &src) {
            continue;
        }
        let name = file.strip_prefix(&src).unwrap().display().to_string();
        for line in unlimited_sends(&code(&file)) {
            wrong.push(format!(
                "{name}, code line {line}: .send() without .limited() or .timeout("
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn the_check_sees_what_it_looks_for() {
    assert_eq!(
        unlimited_sends("let r = http\n    .get(u)\n    .send()\n    .await;"),
        [3]
    );
    assert!(unlimited_sends("let r = http\n    .get(u)\n    .limited()\n    .send();").is_empty());
    assert!(unlimited_sends("let r = req.timeout(t).send().await;").is_empty());
    assert_eq!(
        std_time_names(
            "use std::time::{Duration, Instant};\nlet t = std::time::SystemTime::now();"
        ),
        ["Duration", "Instant", "SystemTime"]
    );
    assert_eq!(std_time_names("use std::time::Duration;"), ["Duration"]);
    assert_eq!(std_time_names("use std::time::*;"), ["*"]);
}
