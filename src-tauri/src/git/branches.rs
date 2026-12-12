//! Branches: which the repository has, making a new one where the user is, and going to another.

use std::path::Path;

use serde::Serialize;

use crate::error::{Error, Result};

use super::process::{current_branch, git, git_write, split};

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    pub name: String,
    /// It is the branch checked out, which the next commit goes to.
    pub current: bool,
}

/// The local branches of the repository around the deck `file`, by name. Before the first commit
/// that is the one branch checked out, which git itself does not list yet.
pub fn branches(file: &Path) -> Result<Vec<Branch>> {
    let (dir, _) = split(file)?;
    let current = current_branch(dir);
    let listed = git(dir, &["for-each-ref", "--format=%(refname)", "refs/heads/"]);
    let listed = String::from_utf8_lossy(&listed.unwrap_or_default()).into_owned();
    let mut names: Vec<String> = listed
        .lines()
        .filter_map(|name| name.strip_prefix("refs/heads/"))
        .map(String::from)
        .collect();
    if let Some(current) = &current {
        if !names.contains(current) {
            names.push(current.clone());
            names.sort();
        }
    }
    Ok(names
        .into_iter()
        .map(|name| Branch {
            current: current.as_ref() == Some(&name),
            name,
        })
        .collect())
}

/// Makes the branch `name` at the commit checked out and goes to it. The files and what is staged
/// stay as they are, so the next commit takes them to the new branch. Works before the first
/// commit and with a commit checked out instead of a branch.
pub fn create_branch(file: &Path, name: &str) -> Result<()> {
    let (dir, _) = split(file)?;
    let name = name.trim();
    if !is_branch_name(dir, name) {
        return Err(Error::msg("That is not a name a branch can have."));
    }
    // Before the first commit the branch checked out is not there to be found yet.
    if exists(dir, name) || current_branch(dir).as_deref() == Some(name) {
        return Err(Error::msg(format!("A branch named {name} already exists.")));
    }
    git_write(dir, &["switch", "-q", "-c", name], b"")?;
    Ok(())
}

/// Goes to the local branch `name`, as `git switch` does: changes not committed come along, and
/// git refuses, saying which files, when the other branch would overwrite them. A branch
/// without the deck is refused too: the open deck would be gone.
pub fn switch_branch(file: &Path, name: &str) -> Result<()> {
    let (dir, deck) = split(file)?;
    if !exists(dir, name) {
        return Err(Error::msg(format!("There is no branch named {name}.")));
    }
    let has = |rev: &str| git(dir, &["cat-file", "-e", &format!("{rev}:./{deck}")]).is_some();
    if has("HEAD") && !has(&format!("refs/heads/{name}")) {
        return Err(Error::msg(format!(
            "The branch {name} does not have this deck."
        )));
    }
    git_write(dir, &["switch", "-q", "--no-guess", name], b"")?;
    Ok(())
}

/// Whether git takes `name` as the name of a branch. Git also reads names such as `@{-1}` (the
/// branch before this one) here, which stand for a branch but are not a name for a new one.
fn is_branch_name(dir: &Path, name: &str) -> bool {
    let checked = git(dir, &["check-ref-format", "--branch", name]);
    checked.is_some_and(|out| String::from_utf8_lossy(&out).trim_end() == name)
}

/// Whether the repository has a local branch `name`.
fn exists(dir: &Path, name: &str) -> bool {
    let full = format!("refs/heads/{name}");
    !name.is_empty() && git(dir, &["show-ref", "--verify", "--quiet", &full]).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::fixtures::*;
    use crate::git::{changes, commit, stage_all};
    use std::fs;

    /// A repository with a deck committed on `main`.
    fn committed() -> Repo {
        let repo = Repo::new();
        repo.run(&["checkout", "-q", "-b", "main"]);
        repo.write("talk/deck.html", &deck(&["a=A"]));
        repo.commit("first");
        repo
    }

    fn names(repo: &Repo) -> Vec<(String, bool)> {
        let listed = branches(&repo.deck()).unwrap();
        listed.into_iter().map(|b| (b.name, b.current)).collect()
    }

    fn error(result: Result<()>) -> String {
        result.unwrap_err().to_string()
    }

    #[test]
    fn lists_the_local_branches_with_the_one_checked_out() {
        let repo = committed();
        repo.run(&["branch", "talks/q3"]);
        repo.run(&["branch", "draft"]);
        assert_eq!(
            names(&repo),
            [
                ("draft".to_string(), false),
                ("main".to_string(), true),
                ("talks/q3".to_string(), false)
            ]
        );
    }

    #[test]
    fn lists_the_branch_of_a_repository_without_a_commit() {
        let repo = Repo::new();
        repo.run(&["checkout", "-q", "-b", "main"]);
        repo.write("talk/deck.html", &deck(&["a=A"]));
        assert_eq!(names(&repo), [("main".to_string(), true)]);
    }

    #[test]
    fn no_branch_is_current_while_a_commit_is_checked_out() {
        let repo = committed();
        repo.run(&["checkout", "-q", "--detach"]);
        assert_eq!(names(&repo), [("main".to_string(), false)]);
    }

    #[test]
    fn creates_a_branch_and_goes_to_it_with_every_change() {
        let repo = committed();
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        repo.write("talk/assets/new.png", "png");
        repo.run(&["add", "talk/assets/new.png"]);

        create_branch(&repo.deck(), " talks/q3 ").unwrap();
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(found.branch.as_deref(), Some("talks/q3"));
        assert_eq!(found.slides.len(), 2, "the change not committed is there");
        assert_eq!(found.staged_files, 1, "and so is what was staged");
        assert_eq!(
            names(&repo),
            [("main".to_string(), false), ("talks/q3".to_string(), true)]
        );

        // The next commit goes to the new branch, and leaves the old one where it was.
        stage_all(&repo.deck()).unwrap();
        commit(&repo.deck(), "second").unwrap();
        repo.run(&["switch", "-q", "main"]);
        assert_eq!(fs::read_to_string(repo.deck()).unwrap(), deck(&["a=A"]));
    }

    #[test]
    fn creates_a_branch_before_the_first_commit() {
        let repo = Repo::new();
        repo.run(&["checkout", "-q", "-b", "main"]);
        repo.write("talk/deck.html", &deck(&["a=A"]));
        repo.run(&["add", "-A"]);

        create_branch(&repo.deck(), "draft").unwrap();
        assert_eq!(names(&repo), [("draft".to_string(), true)]);
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(found.branch.as_deref(), Some("draft"));
        assert_eq!(found.staged_files, 1, "what was staged still is");
        commit(&repo.deck(), "first").unwrap();
        assert_eq!(names(&repo), [("draft".to_string(), true)]);
    }

    #[test]
    fn creates_a_branch_from_a_commit_checked_out() {
        let repo = committed();
        repo.run(&["checkout", "-q", "--detach"]);
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        repo.commit("on no branch");
        repo.write("talk/deck.html", &deck(&["a=A", "b=B", "c=C"]));
        assert!(changes(&repo.deck()).unwrap().detached);

        create_branch(&repo.deck(), "rescue").unwrap();
        let found = changes(&repo.deck()).unwrap();
        assert!(!found.detached);
        assert_eq!(found.branch.as_deref(), Some("rescue"));
        assert_eq!(found.commit.unwrap().subject, "on no branch");
        assert_eq!(
            fs::read_to_string(repo.deck()).unwrap(),
            deck(&["a=A", "b=B", "c=C"]),
            "the change not committed is there"
        );
    }

    #[test]
    fn refuses_a_name_that_is_taken() {
        let repo = committed();
        repo.run(&["branch", "draft"]);
        for name in ["draft", "main"] {
            assert_eq!(
                error(create_branch(&repo.deck(), name)),
                format!("A branch named {name} already exists.")
            );
        }
        assert_eq!(
            changes(&repo.deck()).unwrap().branch.as_deref(),
            Some("main")
        );

        // Before the first commit the branch checked out is taken too.
        let fresh = Repo::new();
        fresh.run(&["checkout", "-q", "-b", "main"]);
        fresh.write("talk/deck.html", &deck(&["a=A"]));
        assert_eq!(
            error(create_branch(&fresh.deck(), "main")),
            "A branch named main already exists."
        );
    }

    #[test]
    fn refuses_a_name_a_branch_cannot_have() {
        let repo = committed();
        repo.run(&["branch", "other"]);
        repo.run(&["switch", "-q", "other"]);
        repo.run(&["switch", "-q", "main"]);
        for name in [
            "",
            "  ",
            "two words",
            "-x",
            "--force",
            "a..b",
            "a~1",
            "end.lock",
            "@{-1}",
            "/a",
            "a/",
            "a:b",
            "HEAD",
        ] {
            assert_eq!(
                error(create_branch(&repo.deck(), name)),
                "That is not a name a branch can have.",
                "{name:?}"
            );
        }
        assert_eq!(
            names(&repo),
            [("main".to_string(), true), ("other".to_string(), false)]
        );
    }

    #[test]
    fn switches_to_another_branch_and_its_deck() {
        let repo = committed();
        repo.run(&["switch", "-q", "-c", "draft"]);
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        repo.commit("second");

        switch_branch(&repo.deck(), "main").unwrap();
        assert_eq!(fs::read_to_string(repo.deck()).unwrap(), deck(&["a=A"]));
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(found.branch.as_deref(), Some("main"));
        assert_eq!(found.commit.unwrap().subject, "first");

        switch_branch(&repo.deck(), "draft").unwrap();
        assert_eq!(
            fs::read_to_string(repo.deck()).unwrap(),
            deck(&["a=A", "b=B"])
        );
    }

    #[test]
    fn takes_changes_along_that_the_other_branch_leaves_alone() {
        let repo = committed();
        repo.run(&["branch", "draft"]);
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        repo.write("talk/assets/new.png", "png");
        repo.run(&["add", "talk/assets/new.png"]);

        switch_branch(&repo.deck(), "draft").unwrap();
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(found.branch.as_deref(), Some("draft"));
        assert_eq!(found.slides.len(), 2);
        assert_eq!(found.staged_files, 1);
    }

    #[test]
    fn a_switch_refused_for_local_changes_keeps_everything() {
        let repo = committed();
        repo.run(&["switch", "-q", "-c", "draft"]);
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        repo.commit("second");
        let mine = deck(&["a=A", "b=B", "c=Mine"]);
        repo.write("talk/deck.html", &mine);
        repo.write("talk/assets/new.png", "png");
        repo.run(&["add", "talk/assets/new.png"]);

        let said = error(switch_branch(&repo.deck(), "main"));
        assert!(said.contains("would be overwritten"), "{said}");
        assert!(said.contains("deck.html"), "{said}");
        assert_eq!(fs::read_to_string(repo.deck()).unwrap(), mine);
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(found.branch.as_deref(), Some("draft"));
        assert_eq!(found.staged_files, 1, "what was staged still is");
        assert!(found.has_unstaged);
    }

    #[test]
    fn switches_only_to_a_local_branch_that_has_the_deck() {
        let repo = Repo::new();
        repo.run(&["checkout", "-q", "-b", "main"]);
        repo.write("readme.txt", "x");
        repo.commit("no deck yet");
        repo.run(&["switch", "-q", "-c", "talk"]);
        repo.write("talk/deck.html", &deck(&["a=A"]));
        repo.commit("the deck");

        assert_eq!(
            error(switch_branch(&repo.deck(), "main")),
            "The branch main does not have this deck."
        );
        assert_eq!(
            error(switch_branch(&repo.deck(), "nowhere")),
            "There is no branch named nowhere."
        );
        // A tag or a commit is not a branch to go to: that would check a commit out.
        repo.run(&["tag", "v1"]);
        assert_eq!(
            error(switch_branch(&repo.deck(), "v1")),
            "There is no branch named v1."
        );
        assert!(repo.deck().exists());
        assert_eq!(
            changes(&repo.deck()).unwrap().branch.as_deref(),
            Some("talk")
        );
    }

    #[test]
    fn a_deck_not_committed_comes_along_to_a_branch_without_it() {
        let repo = Repo::new();
        repo.run(&["checkout", "-q", "-b", "main"]);
        repo.write("readme.txt", "x");
        repo.commit("no deck yet");
        repo.run(&["branch", "other"]);
        repo.write("talk/deck.html", &deck(&["a=A"]));

        switch_branch(&repo.deck(), "other").unwrap();
        assert_eq!(fs::read_to_string(repo.deck()).unwrap(), deck(&["a=A"]));
        assert_eq!(names(&repo)[1], ("other".to_string(), true));
    }
}
