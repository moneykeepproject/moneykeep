//! `cargo xtask push-check <remote> <url>`: the pre-push hook (`scripts/hooks/pre-push`,
//! turned on in a clone with `git config core.hooksPath scripts/hooks`). It reads the
//! refs being pushed from standard input, as git gives them, and refuses the push when a
//! commit in it carries:
//!
//! - **A private value**: anything on the owner's private list, a text file kept outside
//!   every repository, one value per line (`#` starts a comment), matched without regard
//!   to case. `git config moneykeep.privateList <file>` names it. A push to the public
//!   repository without a list is refused.
//! - **An account-style number**: a masked account number, a run of 8 to 17 digits, digit
//!   groups joined by hyphens or spaces, or a CUSIP with a correct check digit. A number
//!   passes when it is already in the remote's main branch, in the commit named by
//!   `git config moneykeep.reviewed`, or in `scripts/hooks/invented-numbers.txt`.
//! - **Private history** (public repository only): a commit that does not descend from
//!   the public history's first commit alone.
//!
//! Added lines, file paths, commit messages, author lines and tag messages are checked.
//! A finding says where and what kind, never the value.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The first commit of the public history.
const PUBLIC_ROOT: &str = "65ad68da0ccbb709e1917ffdf0a984bbfab194c5";
/// The public repository, as `owner/name`.
const PUBLIC_REPO: &str = "moneykeepproject/moneykeep";
const INVENTED: &str = "scripts/hooks/invented-numbers.txt";
/// Shorter entries would match everywhere.
const MIN_ENTRY: usize = 4;
/// Generated files whose numbers are checksums and versions.
const NO_NUMBERS: &[&str] = &["Cargo.lock"];

pub fn run(args: &[String]) -> Result<(), String> {
    let remote = args.first().map_or("", String::as_str);
    let url = args.get(1).map_or(remote, String::as_str);
    let mut refs = String::new();
    std::io::stdin()
        .read_to_string(&mut refs)
        .map_err(|e| format!("push-check: cannot read the refs: {e}"))?;
    let findings = check(Path::new("."), remote, url, &refs, PUBLIC_ROOT)?;
    if findings.is_empty() {
        eprintln!("push-check: nothing personal or private found");
        return Ok(());
    }
    for f in &findings {
        eprintln!("push-check: {f}");
    }
    Err(format!(
        "push refused: {} finding(s). The values are not shown on purpose.",
        findings.len()
    ))
}

/// Whether `url` is the public repository on GitHub, over https or ssh.
fn is_public(url: &str) -> bool {
    let u = url.trim().trim_end_matches('/').to_ascii_lowercase();
    let u = u.strip_suffix(".git").unwrap_or(&u);
    u.strip_suffix(PUBLIC_REPO)
        .is_some_and(|host| host.contains("github.com") && host.ends_with(['/', ':']))
}

fn git_bytes(dir: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let what = args.first().copied().unwrap_or_default();
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .map_err(|e| format!("push-check: cannot start git: {e}"))?;
    if !out.status.success() {
        // git's own message could quote a value, so it is left out.
        return Err(format!("push-check: git {what} failed"));
    }
    Ok(out.stdout)
}

fn git(dir: &Path, args: &[&str]) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&git_bytes(dir, args)?).into_owned())
}

/// A git setting, or `None` when it is not set.
fn setting(dir: &Path, key: &str) -> Option<String> {
    let v = git(dir, &["config", "--get", key]).ok()?;
    let v = v.trim();
    (!v.is_empty()).then(|| v.to_owned())
}

fn is_null(sha: &str) -> bool {
    sha.bytes().all(|b| b == b'0')
}

/// The private list's values in lower case.
fn private_list(dir: &Path) -> Result<Option<Vec<Vec<u8>>>, String> {
    let Some(file) = setting(dir, "moneykeep.privateList") else {
        return Ok(None);
    };
    let file = PathBuf::from(file);
    let text = std::fs::read_to_string(&file)
        .map_err(|_| "push-check: the private list (moneykeep.privateList) cannot be read")?;
    let parent = file.parent().unwrap_or(Path::new("."));
    if git(parent, &["rev-parse", "--show-toplevel"]).is_ok() {
        return Err("push-check: the private list must be kept outside every repository".into());
    }
    let mut list = Vec::new();
    for (i, line) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let v = line.trim();
        if v.is_empty() || v.starts_with('#') {
            continue;
        }
        if v.len() < MIN_ENTRY {
            return Err(format!(
                "push-check: line {} of the private list is shorter than {MIN_ENTRY} characters",
                i + 1
            ));
        }
        list.push(v.to_lowercase().into_bytes());
    }
    if list.is_empty() {
        return Err("push-check: the private list is empty".into());
    }
    Ok(Some(list))
}

/// What the text of one place is checked against.
struct Rules {
    list: Vec<Vec<u8>>,
    findings: BTreeSet<String>,
    /// Account-style numbers and the places they were found.
    numbers: BTreeMap<String, BTreeSet<String>>,
}

impl Rules {
    fn has_private(&self, text: &[u8]) -> bool {
        // UTF-16 text holds a zero byte beside each ASCII letter.
        let bytes: Vec<u8> = text.iter().copied().filter(|b| *b != 0).collect();
        let low = String::from_utf8_lossy(&bytes).to_lowercase().into_bytes();
        self.list
            .iter()
            .any(|v| low.windows(v.len()).any(|w| w == v.as_slice()))
    }

    fn text(&mut self, place: &str, text: &[u8], numbers: bool) {
        if self.has_private(text) {
            self.findings
                .insert(format!("{place}: a value on the private list"));
        }
        if numbers && !text.contains(&0) {
            for n in account_numbers(&String::from_utf8_lossy(text)) {
                self.numbers.entry(n).or_default().insert(place.to_owned());
            }
        }
    }
}

fn check(
    dir: &Path,
    remote: &str,
    url: &str,
    refs: &str,
    root: &str,
) -> Result<Vec<String>, String> {
    let public = is_public(url);
    let list = private_list(dir)?;
    if list.is_none() {
        if public {
            return Err(
                "push-check: set the private list first (git config moneykeep.privateList <file>)"
                    .into(),
            );
        }
        eprintln!("push-check: no private list is set; only account-style numbers are checked");
    }
    let mut rules = Rules {
        list: list.unwrap_or_default(),
        findings: BTreeSet::new(),
        numbers: BTreeMap::new(),
    };

    let mut tips: Vec<String> = Vec::new();
    let mut known: Vec<String> = Vec::new();
    for line in refs.lines() {
        let mut f = line.split_whitespace();
        let (Some(_), Some(new), Some(name), Some(old)) = (f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        if is_null(new) {
            continue; // a deletion
        }
        rules.text("a branch or tag name", name.as_bytes(), true);
        let commit = git(
            dir,
            &["rev-parse", "--verify", &format!("{new}^{{commit}}")],
        )?;
        let commit = commit.trim().to_owned();
        if git(dir, &["cat-file", "-t", new])?.trim() == "tag" {
            let tag = git_bytes(dir, &["cat-file", "tag", new])?;
            // The header holds the tagger's timestamp.
            let body = String::from_utf8_lossy(&tag).into_owned();
            let (head, message) = body.split_once("\n\n").unwrap_or((&body, ""));
            rules.text("a tag's header", head.as_bytes(), false);
            rules.text("a tag's message", message.as_bytes(), true);
        }
        if public {
            let roots = git(dir, &["rev-list", "--max-parents=0", &commit])?;
            if roots.split_whitespace().ne([root]) {
                rules.findings.insert(format!(
                    "{}: not part of the public history (private history must never be pushed here)",
                    short(&commit)
                ));
            }
        }
        if !is_null(old) && git(dir, &["cat-file", "-e", &format!("{old}^{{commit}}")]).is_ok() {
            known.push(old.to_owned());
        }
        tips.push(commit);
    }
    if tips.is_empty() || !rules.findings.is_empty() {
        return Ok(rules.findings.into_iter().collect());
    }

    let mut args = vec!["rev-list".to_owned()];
    args.extend(tips.iter().cloned());
    args.push("--not".into());
    args.extend(known.iter().cloned());
    if !remote.is_empty() && remote != url {
        args.push(format!("--remotes={remote}"));
    }
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    for c in git(dir, &args)?.split_whitespace() {
        commit_text(dir, c, &mut rules)?;
    }

    // Numbers that are public already, or listed as invented.
    let mut bases = known;
    if let Some(r) = setting(dir, "moneykeep.reviewed") {
        bases.push(r);
    }
    let main = format!("refs/remotes/{remote}/main");
    if git(dir, &["rev-parse", "--verify", "--quiet", &main]).is_ok() {
        bases.push(main);
    }
    let mut invented = BTreeSet::new();
    for t in &tips {
        if let Ok(text) = git(dir, &["show", &format!("{t}:{INVENTED}")]) {
            invented.extend(text.lines().map(|l| l.trim().to_owned()));
        }
    }
    for (n, places) in std::mem::take(&mut rules.numbers) {
        let public_already = bases
            .iter()
            .any(|b| git(dir, &["grep", "-qaF", "-e", &n, b, "--"]).is_ok());
        if !invented.contains(&n) && !public_already {
            for p in places {
                rules
                    .findings
                    .insert(format!("{p}: an account-style number"));
            }
        }
    }
    Ok(rules.findings.into_iter().collect())
}

fn short(sha: &str) -> &str {
    sha.get(..10).unwrap_or(sha)
}

/// Checks one commit: its author and committer, its message, the paths it touches and
/// the lines it adds (a merge is compared with each parent).
fn commit_text(dir: &Path, sha: &str, rules: &mut Rules) -> Result<(), String> {
    let id = short(sha);
    let people = git_bytes(dir, &["show", "-s", "--format=%an%n%ae%n%cn%n%ce", sha])?;
    rules.text(
        &format!("{id}: the author or committer"),
        &people,
        // A no-reply address starts with a public account id.
        false,
    );
    let message = git_bytes(dir, &["show", "-s", "--format=%B", sha])?;
    rules.text(&format!("{id}: the commit message"), &message, true);

    let paths = git_bytes(
        dir,
        &[
            "diff-tree",
            "-r",
            "-m",
            "--root",
            "--no-commit-id",
            "--name-only",
            "--no-renames",
            "-z",
            sha,
        ],
    )?;
    let paths: BTreeSet<String> = paths
        .split(|b| *b == 0)
        .filter(|p| !p.is_empty())
        .map(|p| String::from_utf8_lossy(p).into_owned())
        .collect();
    for path in &paths {
        let before = rules.findings.len() + rules.numbers.len();
        rules.text(&format!("{id}: a file name"), path.as_bytes(), true);
        // A name that is itself a finding is not shown.
        let shown = if rules.findings.len() + rules.numbers.len() > before
            || rules.has_private(path.as_bytes())
        {
            "(a file)"
        } else {
            path.as_str()
        };
        let numbers = !NO_NUMBERS.iter().any(|n| path.ends_with(n));
        let diff = git_bytes(
            dir,
            &[
                "--literal-pathspecs",
                "diff-tree",
                "-p",
                "-m",
                "--root",
                "--no-commit-id",
                "--no-renames",
                "--no-ext-diff",
                "--no-textconv",
                "--no-color",
                "--text",
                "-U0",
                sha,
                "--",
                path,
            ],
        )?;
        let mut line_no = 0_usize;
        let mut in_hunk = false;
        for line in diff.split(|b| *b == b'\n') {
            if line.starts_with(b"@@") {
                in_hunk = true;
                line_no = new_start(line);
            } else if line.starts_with(b"diff --git ") {
                in_hunk = false;
            } else if in_hunk && let Some(added) = line.strip_prefix(b"+") {
                rules.text(&format!("{id}: {shown}:{line_no}"), added, numbers);
                line_no += 1;
            }
        }
    }
    Ok(())
}

/// The first new line number of a hunk header (`@@ -a,b +c,d @@`).
fn new_start(header: &[u8]) -> usize {
    String::from_utf8_lossy(header)
        .split_once('+')
        .and_then(|(_, r)| r.split([',', ' ']).next()?.parse().ok())
        .unwrap_or(0)
}

/// The account-style numbers in a line, as written.
fn account_numbers(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let at = |i: usize| chars.get(i).copied();
    let mut out = Vec::new();
    let mut i = 0;
    while let Some(c) = at(i) {
        let prev = i.checked_sub(1).and_then(at);
        if is_mask(c) && prev != Some(c) {
            let digits = (i..).find(|j| at(*j) != Some(c)).unwrap_or(i);
            let end = (digits..)
                .find(|j| !at(*j).is_some_and(|d| d.is_ascii_digit()))
                .unwrap_or(digits);
            if digits - i >= 3
                && (3..=6).contains(&(end - digits))
                && !at(end).is_some_and(char::is_alphanumeric)
            {
                out.push(slice(&chars, i, end));
                i = end;
                continue;
            }
        }
        if c.is_ascii_alphanumeric() && !prev.is_some_and(char::is_alphanumeric) {
            let end = group_end(&chars, i);
            let text = slice(&chars, i, end);
            // Part of a decimal number or a longer hyphenated code.
            let joined = |edge: Option<char>, next: Option<char>| {
                matches!(edge, Some('.' | '-')) && next.is_some_and(|n| n.is_ascii_alphanumeric())
            };
            let part = joined(prev, i.checked_sub(2).and_then(at)) || joined(at(end), at(end + 1));
            if !part && (is_account(&text) || is_cusip(&text)) {
                out.push(text);
            }
            i = end.max(i + 1);
            continue;
        }
        i += 1;
    }
    out
}

fn is_mask(c: char) -> bool {
    matches!(c, 'X' | 'x' | '*' | '•' | '#')
}

fn slice(chars: &[char], from: usize, to: usize) -> String {
    chars.iter().skip(from).take(to - from).collect()
}

/// The end of the word at `i`, with any digit groups that follow a digit group after a
/// single hyphen or space.
fn group_end(chars: &[char], i: usize) -> usize {
    let word = |from: usize| {
        (from..)
            .find(|j| !chars.get(*j).is_some_and(|c| c.is_alphanumeric()))
            .unwrap_or(from)
    };
    let digits = |from: usize, to: usize| {
        to > from
            && chars
                .iter()
                .skip(from)
                .take(to - from)
                .all(char::is_ascii_digit)
    };
    let mut end = word(i);
    let mut last = i;
    while digits(last, end) {
        let next = word(end + 1);
        let sep = chars.get(end).copied();
        let ok = match sep {
            Some('-') => digits(end + 1, next),
            // Spaces also separate table figures: only groups of four, as on cards.
            Some(' ') => digits(end + 1, next) && next - end == 5 && end - last == 4,
            _ => false,
        };
        if !ok {
            break;
        }
        last = end + 1;
        end = next;
    }
    end
}

/// 8 to 17 digits that are not a date or a range of years, or a social security number.
fn is_account(text: &str) -> bool {
    let groups: Vec<&str> = text.split(['-', ' ']).collect();
    if !groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let lens: Vec<usize> = groups.iter().map(|g| g.len()).collect();
    let total: usize = lens.iter().sum();
    if lens == [3, 2, 4] {
        return true;
    }
    if !(8..=17).contains(&total) || lens.iter().any(|l| *l < 3) {
        return false;
    }
    let year = |g: &str| g.len() == 4 && (g.starts_with("19") || g.starts_with("20"));
    match groups.as_slice() {
        [one] => !is_date(one),
        [a, b] => !(year(a) && year(b)),
        _ => true,
    }
}

/// `YYYYMMDD` or `MMDDYYYY`, or `YYYYMMDD` with a time after it.
fn is_date(digits: &str) -> bool {
    let part = |from: usize, to: usize| {
        digits
            .get(from..to)
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0)
    };
    let day = |y: u32, m: u32, d: u32| {
        (1900..=2099).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&d)
    };
    let ymd = day(part(0, 4), part(4, 6), part(6, 8));
    match digits.len() {
        8 => ymd || day(part(4, 8), part(0, 2), part(2, 4)),
        12 => ymd && part(8, 10) < 24 && part(10, 12) < 60,
        14 => ymd && part(8, 10) < 24 && part(10, 12) < 60 && part(12, 14) < 60,
        _ => false,
    }
}

/// Nine characters, at least one a letter, with a correct CUSIP check digit.
fn is_cusip(text: &str) -> bool {
    let b = text.as_bytes();
    let upper = b
        .iter()
        .all(|c| c.is_ascii_digit() || c.is_ascii_uppercase());
    let start = b.iter().take(3).all(u8::is_ascii_digit);
    if b.len() != 9 || !upper || !start || !b.iter().any(u8::is_ascii_uppercase) {
        return false;
    }
    let mut sum = 0_u32;
    for (i, c) in b.iter().take(8).enumerate() {
        let v = char::from(*c).to_digit(36).unwrap_or(0) * if i % 2 == 1 { 2 } else { 1 };
        sum += v / 10 + v % 10;
    }
    b.last()
        .is_some_and(|c| c.is_ascii_digit() && u32::from(c - b'0') == (10 - sum % 10) % 10)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    const PUBLIC_URL: &str = "https://github.com/moneykeepproject/moneykeep.git";

    /// Written in parts, so that this file passes its own check.
    fn account() -> String {
        ["4471", "902", "6635"].concat()
    }

    struct Repo {
        dir: tempfile::TempDir,
        list: tempfile::TempDir,
        root: String,
    }

    impl Repo {
        /// A repository with one public commit, and a private list with one value.
        fn new() -> Self {
            let mut r = Repo {
                dir: tempfile::tempdir().unwrap(),
                list: tempfile::tempdir().unwrap(),
                root: String::new(),
            };
            r.git(&["init", "-q", "-b", "main"]);
            r.git(&["config", "user.name", "Test"]);
            r.git(&["config", "user.email", "test@example.com"]);
            r.git(&["config", "commit.gpgsign", "false"]);
            r.git(&["config", "core.hooksPath", "none"]);
            let list = r.list.path().join("list.txt");
            std::fs::write(&list, "# made up\nHidden Harbor Bank\n").unwrap();
            r.git(&["config", "moneykeep.privateList", list.to_str().unwrap()]);
            r.root = r.commit("a.txt", "hello\n", "First");
            r
        }

        fn git(&self, args: &[&str]) -> String {
            git(self.dir.path(), args).unwrap().trim().to_owned()
        }

        fn commit(&self, file: &str, text: &str, message: &str) -> String {
            std::fs::write(self.dir.path().join(file), text).unwrap();
            self.git(&["add", "-A"]);
            self.git(&["commit", "-q", "-m", message]);
            self.git(&["rev-parse", "HEAD"])
        }

        fn push_to(&self, url: &str, tip: &str) -> Result<Vec<String>, String> {
            let refs = format!("refs/heads/main {tip} refs/heads/main {}\n", "0".repeat(40));
            check(self.dir.path(), "up", url, &refs, &self.root)
        }

        fn push(&self, tip: &str) -> Vec<String> {
            self.push_to(PUBLIC_URL, tip).unwrap()
        }
    }

    #[test]
    fn a_clean_push_passes() {
        let r = Repo::new();
        let tip = r.commit("b.txt", "Harbor Bank, 25,000.00 on 2026-10-15\n", "More");
        assert_eq!(r.push(&tip), Vec::<String>::new());
    }

    #[test]
    fn private_values_are_blocked_wherever_they_are_and_never_shown() {
        let secret = "hidden HARBOR bank";
        for place in [
            "content",
            "message",
            "path",
            "author",
            "utf16",
            "removed later",
        ] {
            let r = Repo::new();
            let tip = match place {
                "content" => r.commit("b.txt", &format!("x {secret} y\n"), "More"),
                "message" => r.commit("b.txt", "x\n", &format!("From {secret}")),
                "path" => r.commit(&format!("{secret}.txt"), "x\n", "More"),
                "author" => {
                    r.git(&["config", "user.name", secret]);
                    r.commit("b.txt", "x\n", "More")
                }
                "utf16" => {
                    let wide: String = secret.chars().flat_map(|c| [c, '\0']).collect();
                    r.commit("b.txt", &wide, "More")
                }
                _ => {
                    r.commit("b.txt", secret, "More");
                    r.commit("b.txt", "gone\n", "Take it out")
                }
            };
            let found = r.push(&tip);
            assert!(!found.is_empty(), "{place}");
            let shown = found.join("\n").to_lowercase();
            assert!(!shown.contains("harbor"), "{place}: {shown}");
        }
    }

    #[test]
    fn account_numbers_are_blocked_until_reviewed_or_listed() {
        let r = Repo::new();
        let tip = r.commit("b.txt", &format!("one\nacct {}\n", account()), "More");
        let found = r.push(&tip);
        assert_eq!(found.len(), 1);
        assert!(found[0].ends_with("b.txt:2: an account-style number"));
        assert!(!found[0].contains(&account()));
        // Reviewed already.
        r.git(&["config", "moneykeep.reviewed", &tip]);
        assert_eq!(r.push(&tip), Vec::<String>::new());
        r.git(&["config", "--unset", "moneykeep.reviewed"]);
        // Listed as invented.
        std::fs::create_dir_all(r.dir.path().join("scripts/hooks")).unwrap();
        let tip = r.commit(INVENTED, &format!("# made up\n{}\n", account()), "List it");
        assert_eq!(r.push(&tip), Vec::<String>::new());
    }

    #[test]
    fn private_history_is_blocked_from_the_public_repository_only() {
        let r = Repo::new();
        r.git(&["checkout", "-q", "--orphan", "private"]);
        let private = r.commit("p.txt", "private work\n", "Private");
        assert!(r.push(&private)[0].contains("not part of the public history"));
        assert_eq!(
            r.push_to("https://github.com/moneykeepproject/archive.git", &private),
            Ok(vec![])
        );
        // Merged into the public line.
        r.git(&["checkout", "-q", "main"]);
        r.git(&[
            "merge",
            "-q",
            "--allow-unrelated-histories",
            "-m",
            "Merge",
            "private",
        ]);
        let merged = r.git(&["rev-parse", "HEAD"]);
        assert!(r.push(&merged)[0].contains("not part of the public history"));
    }

    #[test]
    fn a_tag_message_is_checked_and_a_deletion_passes() {
        let r = Repo::new();
        r.git(&["tag", "-a", "v1", "-m", "For Hidden Harbor Bank"]);
        let tag = r.git(&["rev-parse", "v1"]);
        assert_eq!(
            r.push(&tag),
            ["a tag's message: a value on the private list"]
        );
        assert_eq!(r.push(&"0".repeat(40)), Vec::<String>::new());
    }

    #[test]
    fn a_missing_empty_or_committed_list_stops_the_push() {
        let r = Repo::new();
        let list = r.list.path().join("list.txt");
        std::fs::write(&list, "# nothing\n").unwrap();
        assert!(r.push_to(PUBLIC_URL, &r.root).is_err());
        std::fs::remove_file(&list).unwrap();
        assert!(r.push_to(PUBLIC_URL, &r.root).is_err());
        let inside = r.dir.path().join("list.txt");
        std::fs::write(&inside, "Hidden Harbor Bank\n").unwrap();
        r.git(&["config", "moneykeep.privateList", inside.to_str().unwrap()]);
        assert!(r.push_to(PUBLIC_URL, &r.root).is_err());
        r.git(&["config", "--unset", "moneykeep.privateList"]);
        assert!(r.push_to(PUBLIC_URL, &r.root).is_err());
        assert!(r.push_to("https://example.com/fork.git", &r.root).is_ok());
    }

    #[test]
    fn which_numbers_look_like_accounts() {
        let a = account();
        let hits = [
            format!("Account {a}."),
            format!("<ACCTID>{a}<X>"),
            ["file_XXX", "471_x"].concat(),
            ["****", "4471"].concat(),
            ["4471", "-", "9026"].concat(),
            ["4471", " 9026", " 6635", " 1180"].concat(),
            ["447", "-", "19", "-", "0266"].concat(),
            // A real CUSIP format with a correct check digit (Apple's bonds use letters).
            ["037833", "AK", "6"].concat(),
        ];
        for h in hits {
            assert_eq!(account_numbers(&h).len(), 1, "a miss");
        }
        for clean in [
            "2026-10-20 and 20261020120000 and 10202026",
            "1,234,567.89 and 0.123456789",
            "years 2025-2026",
            "**1234** in bold, ## 2026",
            "9a7ac20be9b7726e0bbdbf974c059676",
            "100 200 300 4000",
            "0123-4567-89ab",
        ] {
            assert_eq!(account_numbers(clean), Vec::<String>::new(), "{clean}");
        }
    }

    #[test]
    fn the_public_repository_is_recognised() {
        for u in [
            PUBLIC_URL,
            "https://github.com/MoneyKeepProject/moneykeep",
            "git@github.com:moneykeepproject/moneykeep.git",
            "https://user@github.com/moneykeepproject/moneykeep/",
        ] {
            assert!(is_public(u), "{u}");
        }
        for u in [
            "https://github.com/moneykeepproject/moneykeep-private-archive.git",
            "https://github.com/someone/moneykeep.git",
        ] {
            assert!(!is_public(u), "{u}");
        }
    }
}
