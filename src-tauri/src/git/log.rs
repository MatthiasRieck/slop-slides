//! The commits of the repository, newest first, for the commit graph: each with its parents and
//! the branches, remotes and tags that point at it.

use std::path::Path;

use serde::Serialize;

use crate::error::{Error, Result};

use super::process::{git, head_oid, in_work_tree, split};

/// How many commits the graph shows unless it asks for another number.
const DEFAULT_LIMIT: usize = 300;

/// Between the fields of a commit; commits end with NUL.
const FIELD: char = '\x1f';

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RefKind {
    /// What is checked out: the current branch, or `HEAD` itself while a commit is.
    Head,
    /// Another local branch.
    Branch,
    Remote,
    Tag,
}

/// A name that points at a commit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRef {
    pub kind: RefKind,
    /// Without its `refs/…/` prefix: `main`, `origin/main`, `v1.0`.
    pub name: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphCommit {
    pub hash: String,
    pub short_hash: String,
    /// The full hashes of its parents, the first parent first; none for a root commit.
    pub parents: Vec<String>,
    pub author: String,
    /// When its author made it, in seconds since 1970.
    pub date: i64,
    pub subject: String,
    pub refs: Vec<GraphRef>,
    /// It is the commit checked out.
    pub head: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitGraph {
    /// Newest first, and every commit before its parents.
    pub commits: Vec<GraphCommit>,
    /// The repository has changes that are not committed, new files included.
    pub uncommitted: bool,
    /// The repository has more commits than were asked for.
    pub has_more: bool,
}

/// The newest `limit` commits (300 unless said) of every branch, remote and tag of the
/// repository around the deck `file`, and of what is checked out. Stashes are left out. A
/// repository without a commit has none.
pub fn history(file: &Path, limit: Option<usize>) -> Result<CommitGraph> {
    let (dir, _) = split(file)?;
    if !in_work_tree(dir) {
        return Err(Error::msg("The deck is not in a git repository."));
    }
    let limit = limit.unwrap_or(DEFAULT_LIMIT).max(1);
    let head = head_oid(dir);
    // One more than asked for tells whether there are more.
    let count = format!("--max-count={}", limit + 1);
    let format = format!("--format=%H{FIELD}%h{FIELD}%P{FIELD}%an{FIELD}%at{FIELD}%D{FIELD}%s");
    let mut args = vec![
        "log",
        "--date-order",
        "--decorate=full",
        "--decorate-refs-exclude=refs/stash",
        // With `log.showSignature` on, git prints what it found of a signature before the commit.
        "--no-show-signature",
        "-z",
        &count,
        &format,
        "--branches",
        "--tags",
        "--remotes",
    ];
    // Before the first commit there is no HEAD to start from.
    if head.is_some() {
        args.push("HEAD");
    }
    args.push("--");
    let out = git(dir, &args).ok_or_else(|| Error::msg("Could not read the commits."))?;
    let mut commits = parse(&String::from_utf8_lossy(&out), head.as_deref());
    let has_more = commits.len() > limit;
    commits.truncate(limit);
    Ok(CommitGraph {
        commits,
        uncommitted: uncommitted(dir),
        has_more,
    })
}

/// Whether the repository around `dir` has anything `git status` would list.
fn uncommitted(dir: &Path) -> bool {
    git(dir, &["status", "--porcelain", "-z"]).is_some_and(|out| !out.is_empty())
}

/// The commits `git log` printed in the format of [`history`]; `head` is the commit checked out.
fn parse(out: &str, head: Option<&str>) -> Vec<GraphCommit> {
    out.split('\0')
        .filter_map(|record| parse_commit(record, head))
        .collect()
}

fn parse_commit(record: &str, head: Option<&str>) -> Option<GraphCommit> {
    // The subject is last: whatever it holds, it is not taken for a field.
    let mut fields = record.splitn(7, FIELD);
    // Whatever git printed before a commit (a signature's check, on an older git) is on lines
    // of its own before the hash, and is not part of it.
    let hash = fields.next()?.rsplit('\n').next()?;
    if hash.is_empty() || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let short_hash = fields.next()?;
    let parents = fields.next()?;
    let author = fields.next()?;
    let date = fields.next()?;
    let refs = fields.next()?;
    let subject = fields.next()?;
    Some(GraphCommit {
        hash: hash.into(),
        short_hash: short_hash.into(),
        parents: parents.split_whitespace().map(String::from).collect(),
        author: author.into(),
        date: date.parse().unwrap_or(0),
        subject: subject.into(),
        refs: parse_refs(refs),
        head: head == Some(hash),
    })
}

/// The names of `%D` with full ref names (`HEAD -> refs/heads/main, tag: refs/tags/v1, …`):
/// what is checked out first, then local branches, remotes and tags. A remote's own `HEAD`,
/// which only says what its default branch is, is left out.
fn parse_refs(decoration: &str) -> Vec<GraphRef> {
    let mut refs: Vec<GraphRef> = decoration
        .split(", ")
        .filter_map(|entry| {
            let entry = entry.trim();
            if entry == "HEAD" {
                return Some((RefKind::Head, "HEAD"));
            }
            if let Some(branch) = entry.strip_prefix("HEAD -> refs/heads/") {
                return Some((RefKind::Head, branch));
            }
            if let Some(tag) = entry.strip_prefix("tag: refs/tags/") {
                return Some((RefKind::Tag, tag));
            }
            if let Some(branch) = entry.strip_prefix("refs/heads/") {
                return Some((RefKind::Branch, branch));
            }
            let remote = entry.strip_prefix("refs/remotes/")?;
            (!remote.ends_with("/HEAD")).then_some((RefKind::Remote, remote))
        })
        .map(|(kind, name)| GraphRef {
            kind,
            name: name.into(),
        })
        .collect();
    refs.sort_by_key(|r| match r.kind {
        RefKind::Head => 0,
        RefKind::Branch => 1,
        RefKind::Remote => 2,
        RefKind::Tag => 3,
    });
    refs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::fixtures::*;

    /// A repository with a deck committed on `main`.
    fn committed() -> Repo {
        let repo = Repo::new();
        repo.run(&["checkout", "-q", "-b", "main"]);
        repo.write("talk/deck.html", &deck(&["a=A"]));
        repo.commit("first");
        repo
    }

    /// Another commit, with a slide of that name added to the deck.
    fn add(repo: &Repo, subject: &str) {
        let now = std::fs::read_to_string(repo.deck()).unwrap_or_default();
        repo.write("talk/deck.html", &format!("{now}<!-- {subject} -->\n"));
        repo.commit(subject);
    }

    fn graph(repo: &Repo) -> CommitGraph {
        history(&repo.deck(), None).unwrap()
    }

    fn subjects(graph: &CommitGraph) -> Vec<&str> {
        graph.commits.iter().map(|c| c.subject.as_str()).collect()
    }

    fn named<'a>(graph: &'a CommitGraph, subject: &str) -> &'a GraphCommit {
        let found = graph.commits.iter().find(|c| c.subject == subject);
        found.unwrap_or_else(|| panic!("no commit {subject}"))
    }

    fn refs(commit: &GraphCommit) -> Vec<(RefKind, &str)> {
        let refs = commit.refs.iter();
        refs.map(|r| (r.kind, r.name.as_str())).collect()
    }

    #[test]
    fn lists_a_line_of_commits_newest_first_with_their_parents() {
        let repo = committed();
        add(&repo, "second");
        add(&repo, "third");
        let found = graph(&repo);
        assert_eq!(subjects(&found), ["third", "second", "first"]);
        let [third, second, first] = &found.commits[..] else {
            panic!("three commits");
        };
        assert_eq!(third.parents, std::slice::from_ref(&second.hash));
        assert_eq!(second.parents, std::slice::from_ref(&first.hash));
        assert!(first.parents.is_empty(), "the root has no parent");
        assert_eq!(third.hash.len(), 40);
        assert!(third.hash.starts_with(&third.short_hash));
        assert!(third.short_hash.len() < 40);
        assert_eq!(third.author, "Test");
        assert!(third.date > 1_600_000_000);
        assert!(third.head && !second.head && !first.head);
        assert_eq!(refs(third), [(RefKind::Head, "main")]);
        assert!(!found.uncommitted);
        assert!(!found.has_more);
    }

    #[test]
    fn lists_a_merge_with_both_parents_and_the_other_branch() {
        let repo = committed();
        repo.run(&["checkout", "-q", "-b", "side"]);
        repo.write("talk/assets/side.txt", "side");
        repo.commit("on side");
        repo.run(&["checkout", "-q", "main"]);
        add(&repo, "on main");
        repo.run(&["merge", "-q", "--no-ff", "-m", "merge side", "side"]);

        let found = graph(&repo);
        assert_eq!(found.commits.len(), 4);
        let merge = &found.commits[0];
        assert_eq!(merge.subject, "merge side");
        assert_eq!(
            merge.parents,
            [
                named(&found, "on main").hash.clone(),
                named(&found, "on side").hash.clone()
            ],
            "the first parent is the branch merged into"
        );
        assert_eq!(refs(named(&found, "on side")), [(RefKind::Branch, "side")]);
        assert_eq!(subjects(&found)[3], "first");
    }

    #[test]
    fn lists_commits_only_another_branch_has() {
        let repo = committed();
        repo.run(&["checkout", "-q", "-b", "side"]);
        add(&repo, "on side");
        repo.run(&["checkout", "-q", "main"]);
        let found = graph(&repo);
        assert_eq!(subjects(&found), ["on side", "first"]);
        assert!(named(&found, "first").head);
        assert!(!named(&found, "on side").head);
    }

    #[test]
    fn names_what_points_at_a_commit_by_kind() {
        let repo = committed();
        repo.run(&["branch", "talks/q3"]);
        repo.run(&["tag", "v1.0"]);
        repo.run(&["tag", "-a", "-m", "release", "release/1"]);
        repo.run(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
        repo.run(&["update-ref", "refs/remotes/origin/feature/x", "HEAD"]);
        let head = ["symbolic-ref", "refs/remotes/origin/HEAD"];
        repo.run(&[head[0], head[1], "refs/remotes/origin/main"]);

        let found = graph(&repo);
        assert_eq!(
            refs(&found.commits[0]),
            [
                (RefKind::Head, "main"),
                (RefKind::Branch, "talks/q3"),
                (RefKind::Remote, "origin/main"),
                (RefKind::Remote, "origin/feature/x"),
                (RefKind::Tag, "v1.0"),
                (RefKind::Tag, "release/1"),
            ]
        );
    }

    #[test]
    fn a_commit_checked_out_is_head_without_a_branch() {
        let repo = committed();
        add(&repo, "second");
        repo.run(&["checkout", "-q", "--detach", "HEAD~1"]);
        let found = graph(&repo);
        assert_eq!(subjects(&found), ["second", "first"]);
        let (second, first) = (&found.commits[0], &found.commits[1]);
        assert!(first.head && !second.head);
        assert_eq!(refs(first), [(RefKind::Head, "HEAD")]);
        assert_eq!(refs(second), [(RefKind::Branch, "main")]);
    }

    #[test]
    fn a_commit_checked_out_on_no_branch_is_listed_too() {
        let repo = committed();
        repo.run(&["checkout", "-q", "--detach"]);
        add(&repo, "on no branch");
        let found = graph(&repo);
        assert_eq!(subjects(&found), ["on no branch", "first"]);
        assert_eq!(refs(&found.commits[0]), [(RefKind::Head, "HEAD")]);
    }

    #[test]
    fn a_repository_without_a_commit_has_no_commits() {
        let repo = Repo::new();
        let found = graph(&repo);
        assert!(found.commits.is_empty());
        assert!(!found.has_more);
        assert!(!found.uncommitted, "nor anything to commit");

        repo.write("talk/deck.html", &deck(&["a=A"]));
        let found = graph(&repo);
        assert!(found.commits.is_empty());
        assert!(found.uncommitted, "a new file is a change");
    }

    #[test]
    fn stops_at_the_limit_and_says_there_are_more() {
        let repo = committed();
        add(&repo, "second");
        add(&repo, "third");
        let limited = |limit| history(&repo.deck(), Some(limit)).unwrap();

        let found = limited(2);
        assert_eq!(subjects(&found), ["third", "second"]);
        assert!(found.has_more);
        // The parent past the limit is still named.
        assert_eq!(found.commits[1].parents.len(), 1);

        let found = limited(3);
        assert_eq!(found.commits.len(), 3);
        assert!(!found.has_more, "exactly as many as there are");
        assert!(!limited(50).has_more);
        assert_eq!(limited(0).commits.len(), 1, "at least one");
    }

    #[test]
    fn says_whether_something_is_not_committed() {
        let repo = committed();
        assert!(!graph(&repo).uncommitted);
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        assert!(graph(&repo).uncommitted, "a changed file");
        repo.run(&["add", "-A"]);
        assert!(graph(&repo).uncommitted, "staged is not committed");
        repo.commit("second");
        repo.write("talk/assets/new.png", "png");
        assert!(graph(&repo).uncommitted, "a new file");
    }

    #[test]
    fn leaves_stashes_out() {
        let repo = committed();
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        repo.run(&["stash", "-q"]);
        let found = graph(&repo);
        assert_eq!(subjects(&found), ["first"]);
        assert_eq!(refs(&found.commits[0]), [(RefKind::Head, "main")]);
    }

    #[test]
    fn keeps_a_subject_whatever_it_holds() {
        let repo = committed();
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        repo.commit("fix: a, b (HEAD -> x)\u{1f}and | more");
        let found = graph(&repo);
        assert_eq!(
            found.commits[0].subject,
            "fix: a, b (HEAD -> x)\u{1f}and | more"
        );
        assert_eq!(refs(&found.commits[0]), [(RefKind::Head, "main")]);
    }

    #[test]
    fn what_git_prints_before_a_commit_is_not_its_hash() {
        // `log.showSignature` on a git that does not take `--no-show-signature`.
        let (one, two) = ("a".repeat(40), "b".repeat(40));
        let record = |before: &str, hash: &str, parents: &str| {
            format!(
                "{before}{hash}\u{1f}abc1234\u{1f}{parents}\u{1f}Ada\u{1f}5\u{1f}\u{1f}Subject\0"
            )
        };
        let out = [
            record("No signature\n", &two, &one),
            record(
                "gpg: Signature made today\ngpg: Good signature from \"Ada\"\n",
                &one,
                "",
            ),
        ]
        .concat();
        let found = parse(&out, Some(&two));
        let hashes: Vec<&str> = found.iter().map(|c| c.hash.as_str()).collect();
        assert_eq!(hashes, [two.as_str(), one.as_str()]);
        assert!(found[0].head && !found[1].head);
        assert_eq!(
            found[0].parents,
            std::slice::from_ref(&one),
            "the parent is among them"
        );
        assert!(parse("not a commit\u{1f}a\u{1f}\u{1f}\u{1f}\u{1f}\u{1f}\0", None).is_empty());
    }

    #[test]
    fn a_signature_shown_by_the_users_settings_does_not_get_into_the_commits() {
        let repo = committed();
        add(&repo, "second");
        repo.run(&["config", "log.showSignature", "true"]);
        // A signed commit, where this machine can make one: git prints what it finds of the
        // signature (that it cannot check it, here) before such a commit.
        let key = repo.0.join("key");
        let made = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&key)
            .output();
        let signing = [
            "-c",
            "gpg.format=ssh",
            "-c",
            &format!("user.signingkey={}.pub", key.display()),
            "commit",
            "-q",
            "-S",
            "--allow-empty",
            "-m",
            "signed",
        ];
        let signed = made.is_ok_and(|out| out.status.success())
            && std::process::Command::new("git")
                .args(signing)
                .current_dir(&repo.0)
                .output()
                .is_ok_and(|out| out.status.success());
        let _ = std::fs::remove_file(&key);
        let _ = std::fs::remove_file(key.with_extension("pub"));

        let found = graph(&repo);
        let expected: &[&str] = match signed {
            true => &["signed", "second", "first"],
            false => &["second", "first"],
        };
        assert_eq!(subjects(&found), expected);
        assert!(found.commits[0].head);
        assert_eq!(
            found.commits[0].parents,
            std::slice::from_ref(&found.commits[1].hash)
        );
        assert!(found.commits.iter().all(|c| c.hash.len() == 40));
    }

    #[test]
    fn fails_outside_a_repository() {
        let dir = crate::test_support::TempDir::new("no-git");
        let file = dir.join("deck.html");
        std::fs::write(&file, deck(&["a=A"])).unwrap();
        let error = history(&file, None).unwrap_err().to_string();
        assert_eq!(error, "The deck is not in a git repository.");
    }

    #[test]
    fn reads_the_names_git_prints() {
        let names = |decoration| {
            let refs = parse_refs(decoration).into_iter();
            refs.map(|r| (r.kind, r.name)).collect::<Vec<_>>()
        };
        assert_eq!(names(""), []);
        assert_eq!(
            names("tag: refs/tags/v1, refs/remotes/origin/HEAD, HEAD, refs/heads/main"),
            [
                (RefKind::Head, "HEAD".to_string()),
                (RefKind::Branch, "main".to_string()),
                (RefKind::Tag, "v1".to_string()),
            ]
        );
    }
}
