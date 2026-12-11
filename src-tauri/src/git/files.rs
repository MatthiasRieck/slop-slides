//! The files around a deck (its images and other attachments): those that changed since the
//! last commit and those of its `assets/` folder that did not, whether the deck uses them, and
//! staging, unstaging and discarding one of them.

use std::collections::HashSet;
use std::path::{Component, Path};

use serde::Serialize;

use crate::error::{Error, Result};

use super::diff::Snapshot;
use super::process::{git, git_write, index_changes, paths, split, unstaged_files, untracked};
use super::refs::References;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FileStatus {
    /// The last commit does not have the file.
    Added,
    Modified,
    /// The file is gone from the disk.
    Deleted,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    /// Where the file is, from the deck's folder, with `/` between its parts.
    pub path: String,
    pub status: FileStatus,
    /// The index has the file as it is on disk now, or as gone.
    pub staged: bool,
    /// The deck's source refers to the file.
    pub used: bool,
    /// The ids of the slides whose markup refers to the file; none of a file that is `used`
    /// means that what the slides share refers to it.
    pub slides: Vec<String>,
}

/// A file of the deck's `assets/` folder that is as the last commit has it.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Attachment {
    /// Where the file is, from the deck's folder, with `/` between its parts.
    pub path: String,
    /// The deck's source refers to the file.
    pub used: bool,
    /// The ids of the slides whose markup refers to the file, as [`FileChange::slides`].
    pub slides: Vec<String>,
}

/// A deck read for the files it refers to: all of it, and each of its slides.
pub(super) struct Usage {
    deck: References,
    slides: Vec<(String, References)>,
}

impl Usage {
    /// `source` is the deck and `slides` are its slides.
    pub(super) fn of(source: &str, slides: &[Snapshot]) -> Self {
        let slide = |slide: &Snapshot| (slide.id.clone(), References::of(&slide.markup));
        Self {
            deck: References::of(source),
            slides: slides.iter().map(slide).collect(),
        }
    }

    /// Whether the deck refers to the file `path`, and the ids of the slides that do.
    fn of_file(&self, path: &str) -> (bool, Vec<String>) {
        let slides = self.slides.iter();
        let slides = slides.filter(|(_, refs)| refs.names(path));
        (
            self.deck.names(path),
            slides.map(|(id, _)| id.clone()).collect(),
        )
    }
}

/// The files of the `assets/` folder in `dir` that the repository has and that are not among
/// the `changed` ones, in the order of their paths: what the deck has attached, and whether it
/// still uses it.
pub(super) fn unchanged(dir: &Path, changed: &[FileChange], usage: &Usage) -> Vec<Attachment> {
    let changed: HashSet<&str> = changed.iter().map(|file| file.path.as_str()).collect();
    let mut tracked = paths(git(dir, &["ls-files", "-z", "--", "assets"]));
    tracked.retain(|path| !changed.contains(path.as_str()));
    tracked.sort();
    tracked.dedup();
    tracked
        .into_iter()
        .map(|path| {
            let (used, slides) = usage.of_file(&path);
            Attachment { path, used, slides }
        })
        .collect()
}

/// The files around `dir`, other than the deck `name`, that differ from the last commit or are
/// new, in the order of their paths. Other repositories in the folder (submodules and nested
/// ones) are not files and are left out.
pub(super) fn changed(dir: &Path, name: &str, usage: &Usage) -> Vec<FileChange> {
    // Whatever differs from the commit differs from the index, or the index differs from the
    // commit; new files are in neither.
    let new = untracked(dir);
    let mut found = index_changes(dir);
    let staged: HashSet<String> = found.iter().map(|(path, _)| path.clone()).collect();
    let tracked = unstaged_files(dir).into_iter().map(|path| (path, true));
    let unstaged: Vec<(String, bool)> = tracked
        .chain(new.into_iter().map(|path| (path, false)))
        .collect();
    // A tracked file the index has as committed is in the commit.
    found.extend(
        unstaged
            .iter()
            .filter(|(path, _)| !staged.contains(path))
            .cloned(),
    );
    let unstaged: HashSet<String> = unstaged.into_iter().map(|(path, _)| path).collect();
    found.retain(|(path, _)| path != name);
    found.sort();
    found
        .into_iter()
        .map(|(path, committed)| {
            let (used, slides) = usage.of_file(&path);
            FileChange {
                status: match (dir.join(&path).symlink_metadata().is_ok(), committed) {
                    (false, _) => FileStatus::Deleted,
                    (true, true) => FileStatus::Modified,
                    (true, false) => FileStatus::Added,
                },
                staged: !unstaged.contains(&path),
                used,
                slides,
                path,
            }
        })
        .collect()
}

/// `path` as a file around the deck `file`: an error for the deck itself, for anything that
/// leads out of its folder, and for a folder, which may be a repository of its own.
fn around<'a>(file: &Path, path: &'a str) -> Result<&'a str> {
    let (dir, name) = split(file)?;
    let inside = !path.is_empty()
        && !path.starts_with(['/', '\\'])
        && !path.contains(['\\', ':', '\0'])
        && Path::new(path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
    if !inside {
        return Err(Error::msg(format!("{path} is not in this deck's folder")));
    }
    if path == name {
        return Err(Error::msg("The deck is staged by its slides."));
    }
    // A link to a folder is a file to git; the folder it leads to is not looked at.
    let is_folder = |meta: std::fs::Metadata| meta.is_dir();
    if dir.join(path).symlink_metadata().is_ok_and(is_folder) {
        return Err(Error::msg(format!("{path} is a folder, not a file")));
    }
    Ok(path)
}

/// `git <args> -- <path>` in the deck's folder, with the path taken as it is written rather
/// than as a pattern.
fn on_file(file: &Path, args: &[&str], path: &str) -> Result<()> {
    let (dir, _) = split(file)?;
    let path = around(file, path)?;
    let args = [&["--literal-pathspecs"], args, &["--", path]].concat();
    git_write(dir, &args, b"")?;
    Ok(())
}

/// Stages the file `path` around the deck as it is on disk, or as gone.
pub fn stage_file(file: &Path, path: &str) -> Result<()> {
    on_file(file, &["add", "-A"], path)
}

/// Takes the file `path` around the deck out of the index's changes; the disk keeps it.
pub fn unstage_file(file: &Path, path: &str) -> Result<()> {
    on_file(file, &["reset", "-q"], path)
}

/// Puts the file `path` around the deck back as it was committed, on disk and in the index. A
/// new file stays: nothing could bring it back.
pub fn discard_file(file: &Path, path: &str) -> Result<()> {
    let (dir, _) = split(file)?;
    let path = around(file, path)?;
    // As a file, that is: a folder or another repository (a submodule) the commit has at this
    // path is not something to put back.
    let entry = git(dir, &["ls-tree", "-z", "HEAD", "--", path]).unwrap_or_default();
    let entry = String::from_utf8_lossy(&entry);
    let committed = entry.split_whitespace().nth(1) == Some("blob");
    if committed {
        let args = ["restore", "--source=HEAD", "--staged", "--worktree"];
        return on_file(file, &args, path);
    }
    if dir.join(path).symlink_metadata().is_ok() {
        return Err(Error::msg(format!(
            "{path} is new: the last commit has no version of it to go back to."
        )));
    }
    // Staged as new and gone from the disk since: all that is left of it is in the index.
    unstage_file(file, path)
}

#[cfg(test)]
mod tests {
    use super::super::{changes, commit, stage, stage_all, Change};
    use super::FileStatus::{Added, Deleted, Modified};
    use super::*;
    use crate::git::fixtures::*;
    use std::fs;

    /// What the list says of each file: its path, status, and whether it is staged and used.
    fn listed(repo: &Repo) -> Vec<(String, FileStatus, bool, bool)> {
        let found = changes(&repo.deck()).unwrap();
        let row = |file: &FileChange| (file.path.clone(), file.status, file.staged, file.used);
        found.files.iter().map(row).collect()
    }

    /// A repository whose last commit has a deck showing `assets/a.png` on its slide `a`.
    fn with_image() -> Repo {
        let repo = Repo::new();
        repo.write(
            "talk/deck.html",
            &deck(&["a=<img src='assets/a.png'>", "b=B"]),
        );
        repo.write("talk/assets/a.png", "old");
        repo.commit("First");
        repo
    }

    fn read(repo: &Repo, path: &str) -> String {
        fs::read_to_string(repo.0.join(path)).unwrap()
    }

    #[test]
    fn a_clean_folder_lists_no_files() {
        let repo = with_image();
        assert_eq!(listed(&repo), []);
        repo.write("talk/deck.html", &deck(&["a=A", "b=B"]));
        assert_eq!(listed(&repo), [], "the deck itself is not one of them");
    }

    #[test]
    fn lists_a_new_image_with_the_slides_that_show_it() {
        let repo = with_image();
        repo.write(
            "talk/deck.html",
            &deck(&["a=<img src='assets/a.png'>", "b=<img src='assets/new.png'>"]),
        );
        repo.write("talk/assets/new.png", "new");
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(
            found.files,
            [FileChange {
                path: "assets/new.png".into(),
                status: Added,
                staged: false,
                used: true,
                slides: vec!["b".into()],
            }]
        );
    }

    #[test]
    fn lists_changed_and_deleted_images() {
        let repo = with_image();
        repo.write("talk/assets/gone.png", "x");
        repo.commit("Second");
        repo.write("talk/assets/a.png", "new");
        fs::remove_file(repo.0.join("talk/assets/gone.png")).unwrap();
        assert_eq!(
            listed(&repo),
            [
                ("assets/a.png".into(), Modified, false, true),
                ("assets/gone.png".into(), Deleted, false, false),
            ]
        );
    }

    #[test]
    fn a_file_the_deck_does_not_name_is_unused() {
        let repo = with_image();
        repo.write("talk/notes.txt", "x");
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(listed(&repo), [("notes.txt".into(), Added, false, false)]);
        assert!(found.files[0].slides.is_empty());
    }

    #[test]
    fn a_file_the_shared_part_names_is_used_by_no_slide() {
        let repo = with_image();
        let source = deck(&["a=<img src='assets/a.png'>", "b=B"]).replace(
            "</style>",
            "</style><link rel=stylesheet href=assets/a.css>",
        );
        repo.write("talk/deck.html", &source);
        repo.write("talk/assets/a.css", "x");
        let found = changes(&repo.deck()).unwrap();
        assert!(found.files[0].used);
        assert!(found.files[0].slides.is_empty());
    }

    #[test]
    fn ignored_files_and_files_of_other_folders_are_left_out() {
        let repo = with_image();
        repo.write(".gitignore", "*.tmp\n");
        repo.commit("Ignore");
        repo.write("talk/scratch.tmp", "x");
        repo.write("elsewhere.txt", "x");
        assert_eq!(listed(&repo), []);
    }

    #[test]
    fn stages_and_unstages_one_file() {
        let repo = with_image();
        repo.write("talk/assets/a.png", "new");
        repo.write("talk/notes.txt", "x");
        stage_file(&repo.deck(), "assets/a.png").unwrap();
        assert_eq!(
            listed(&repo),
            [
                ("assets/a.png".into(), Modified, true, true),
                ("notes.txt".into(), Added, false, false),
            ]
        );
        assert_eq!(changes(&repo.deck()).unwrap().staged_files, 1);

        repo.write("talk/assets/a.png", "newer");
        assert!(!listed(&repo)[0].2, "the index has an older version");

        stage_file(&repo.deck(), "notes.txt").unwrap();
        unstage_file(&repo.deck(), "assets/a.png").unwrap();
        assert_eq!(
            listed(&repo),
            [
                ("assets/a.png".into(), Modified, false, true),
                ("notes.txt".into(), Added, true, false),
            ]
        );
        assert_eq!(
            read(&repo, "talk/assets/a.png"),
            "newer",
            "the disk keeps it"
        );
    }

    #[test]
    fn stages_a_deletion() {
        let repo = with_image();
        fs::remove_file(repo.0.join("talk/assets/a.png")).unwrap();
        stage_file(&repo.deck(), "assets/a.png").unwrap();
        assert_eq!(
            listed(&repo),
            [("assets/a.png".into(), Deleted, true, true)]
        );
        commit(&repo.deck(), "Drop the image").unwrap();
        assert_eq!(listed(&repo), []);
    }

    #[test]
    fn a_staged_file_put_back_on_disk_is_still_listed() {
        let repo = with_image();
        repo.write("talk/assets/a.png", "new");
        stage_file(&repo.deck(), "assets/a.png").unwrap();
        repo.write("talk/assets/a.png", "old");
        assert_eq!(
            listed(&repo),
            [("assets/a.png".into(), Modified, false, true)],
            "the next commit would take the staged version"
        );
    }

    #[test]
    fn staging_a_slide_stages_its_new_image_and_the_list_says_so() {
        let repo = with_image();
        repo.write(
            "talk/deck.html",
            &deck(&[
                "a=<img src='assets/new.png'>",
                "b=<img src='assets/other.png'>",
            ]),
        );
        repo.write("talk/assets/new.png", "new");
        repo.write("talk/assets/other.png", "other");
        let slide = Change::Slide {
            id: Some("a".into()),
            old_id: Some("a".into()),
        };
        stage(&repo.deck(), &slide).unwrap();
        assert_eq!(
            listed(&repo),
            [
                ("assets/new.png".into(), Added, true, true),
                ("assets/other.png".into(), Added, false, true),
            ]
        );
    }

    #[test]
    fn stage_all_takes_every_listed_file_whether_the_deck_uses_it_or_not() {
        let repo = with_image();
        repo.write("talk/assets/a.png", "new");
        repo.write("talk/notes.txt", "x");
        stage_all(&repo.deck()).unwrap();
        assert_eq!(
            listed(&repo),
            [
                ("assets/a.png".into(), Modified, true, true),
                ("notes.txt".into(), Added, true, false),
            ]
        );
        assert!(!changes(&repo.deck()).unwrap().has_unstaged);
    }

    #[test]
    fn committing_everything_after_swapping_an_image_leaves_nothing_behind() {
        let repo = with_image();
        fs::remove_file(repo.0.join("talk/assets/a.png")).unwrap();
        repo.write("talk/assets/b.png", "b");
        repo.write("talk/assets/unused.png", "u");
        repo.write(
            "talk/deck.html",
            &deck(&["a=<img src='assets/b.png'>", "b=B"]),
        );
        stage_all(&repo.deck()).unwrap();
        commit(&repo.deck(), "Swap the image").unwrap();
        let found = changes(&repo.deck()).unwrap();
        assert_eq!(found.files, [], "the deleted and the unused one went in");
        assert!(!found.has_unstaged);
        assert_eq!(found.staged_files, 0);
    }

    #[test]
    fn stage_all_leaves_the_files_of_other_folders() {
        let repo = with_image();
        repo.write("elsewhere.txt", "x");
        repo.write("talk/notes.txt", "x");
        stage_all(&repo.deck()).unwrap();
        let found = changes(&repo.deck()).unwrap();
        assert_eq!((found.staged_files, found.staged_elsewhere), (1, 0));
    }

    #[test]
    fn a_file_whose_path_is_part_of_another_the_deck_names_is_unused() {
        let repo = Repo::new();
        repo.write(
            "talk/deck.html",
            &deck(&["a=<img src='assets/logo.png'> see notes.txt", "b=B"]),
        );
        repo.write("talk/assets/logo.png", "logo");
        repo.commit("First");
        repo.write("talk/logo.png", "other");
        repo.write("talk/o.png", "other");
        repo.write("talk/notes.txt", "x");
        assert_eq!(
            listed(&repo),
            [
                ("logo.png".into(), Added, false, false),
                ("notes.txt".into(), Added, false, false),
                ("o.png".into(), Added, false, false),
            ]
        );
        let found = changes(&repo.deck()).unwrap();
        assert!(found.files.iter().all(|file| file.slides.is_empty()));
    }

    #[test]
    fn a_file_the_deck_names_as_a_url_does_is_used() {
        let repo = with_image();
        repo.write(
            "talk/deck.html",
            &deck(&[
                "a=<img src=\"assets/my%20dot.png\">",
                "b=<img src=\"./assets/caf%C3%A9&amp;co.png?v=2\">",
            ]),
        );
        repo.write("talk/assets/my dot.png", "dot");
        repo.write("talk/assets/café&co.png", "cafe");
        let found = changes(&repo.deck()).unwrap();
        let rows = found.files.iter().filter(|file| file.status == Added);
        let rows: Vec<_> = rows
            .map(|file| (file.path.as_str(), file.used, file.slides.join(",")))
            .collect();
        assert_eq!(
            rows,
            [
                ("assets/café&co.png", true, "b".to_string()),
                ("assets/my dot.png", true, "a".to_string()),
            ]
        );

        // Staging the slide brings its image, named as it is.
        let slide = Change::Slide {
            id: Some("a".into()),
            old_id: Some("a".into()),
        };
        stage(&repo.deck(), &slide).unwrap();
        let staged: Vec<_> = listed(&repo).into_iter().filter(|file| file.2).collect();
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0].0, "assets/my dot.png");
    }

    #[test]
    fn lists_the_committed_attachments_that_did_not_change_with_their_use() {
        let repo = with_image();
        repo.write("talk/assets/old.png", "old");
        repo.write("talk/assets/b.css", "x");
        repo.write("talk/notes.txt", "x");
        repo.commit("More");
        let attached = |repo: &Repo| -> Vec<(String, bool, String)> {
            let found = changes(&repo.deck()).unwrap();
            let row = |file: &Attachment| (file.path.clone(), file.used, file.slides.join(","));
            found.attachments.iter().map(row).collect()
        };
        assert_eq!(
            attached(&repo),
            [
                ("assets/a.png".into(), true, "a".into()),
                ("assets/b.css".into(), false, String::new()),
                ("assets/old.png".into(), false, String::new()),
            ],
            "the files of assets/, not the others around the deck"
        );
        assert_eq!(listed(&repo), [], "none of them is a change");

        // One that changes is among the changes instead, and a new one only there.
        repo.write("talk/assets/old.png", "new");
        repo.write("talk/assets/new.png", "new");
        let paths: Vec<String> = attached(&repo).into_iter().map(|file| file.0).collect();
        assert_eq!(paths, ["assets/a.png", "assets/b.css"]);
        stage_file(&repo.deck(), "assets/new.png").unwrap();
        assert_eq!(attached(&repo).len(), 2, "staged as new is still a change");
    }

    /// `git <args>` in `dir`, with submodules of local folders allowed.
    fn git_in(dir: &Path, args: &[&str]) {
        let base = ["-c", "protocol.file.allow=always", "-c", "user.name=Test"];
        let out = std::process::Command::new("git")
            .args(base)
            .args(["-c", "user.email=test@example.com"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&out.stderr);
        assert!(out.status.success(), "{said}");
    }

    #[test]
    fn another_repository_in_the_folder_is_not_one_of_the_files() {
        let repo = with_image();
        // A repository of its own, as a submodule with something not committed in it …
        let other = crate::test_support::TempDir::new("git-other");
        git_in(&other, &["init", "-q"]);
        fs::write(other.join("file.txt"), "one").unwrap();
        git_in(&other, &["add", "-A"]);
        git_in(&other, &["commit", "-q", "-m", "One"]);
        let from = other.to_str().unwrap();
        git_in(&repo.0, &["submodule", "--quiet", "add", from, "talk/sub"]);
        repo.commit("Submodule");
        fs::write(repo.0.join("talk/sub/file.txt"), "two").unwrap();
        // … and one just made in a folder.
        fs::create_dir_all(repo.0.join("talk/nested")).unwrap();
        git_in(&repo.0.join("talk/nested"), &["init", "-q"]);
        fs::write(repo.0.join("talk/nested/file.txt"), "x").unwrap();
        git_in(&repo.0.join("talk/nested"), &["add", "-A"]);
        git_in(&repo.0.join("talk/nested"), &["commit", "-q", "-m", "One"]);

        assert_eq!(listed(&repo), []);
        stage_all(&repo.deck()).unwrap();
        assert_eq!(changes(&repo.deck()).unwrap().staged_files, 0);

        for path in ["sub", "nested", "nested/", "assets"] {
            for act in [stage_file, unstage_file, discard_file] {
                let error = act(&repo.deck(), path).unwrap_err().to_string();
                assert!(error.contains("is a folder, not a file"), "{path}: {error}");
            }
        }
        assert_eq!(read(&repo, "talk/sub/file.txt"), "two", "left as it was");
    }

    #[test]
    fn a_folder_that_is_gone_is_not_put_back_as_a_file() {
        let repo = with_image();
        fs::remove_dir_all(repo.0.join("talk/assets")).unwrap();
        discard_file(&repo.deck(), "assets").unwrap();
        assert!(!repo.0.join("talk/assets").exists(), "only a file is");
        discard_file(&repo.deck(), "assets/a.png").unwrap();
        assert_eq!(read(&repo, "talk/assets/a.png"), "old");
    }

    #[test]
    fn before_the_first_commit_every_file_is_new() {
        let repo = Repo::new();
        repo.write("talk/deck.html", &deck(&["a=<img src='assets/a.png'>"]));
        repo.write("talk/assets/a.png", "image");
        repo.write("talk/notes.txt", "x");
        assert_eq!(
            listed(&repo),
            [
                ("assets/a.png".into(), Added, false, true),
                ("notes.txt".into(), Added, false, false),
            ]
        );

        stage_file(&repo.deck(), "notes.txt").unwrap();
        assert!(listed(&repo)[1].2);
        unstage_file(&repo.deck(), "notes.txt").unwrap();
        assert!(!listed(&repo)[1].2, "unstaging works without a commit");
        assert!(discard_file(&repo.deck(), "notes.txt").is_err());
    }

    #[test]
    fn discarding_puts_a_changed_or_deleted_file_back_as_committed() {
        let repo = with_image();
        repo.write("talk/assets/a.png", "new");
        stage_file(&repo.deck(), "assets/a.png").unwrap();
        discard_file(&repo.deck(), "assets/a.png").unwrap();
        assert_eq!(read(&repo, "talk/assets/a.png"), "old");
        assert_eq!(listed(&repo), [], "and out of the index");

        fs::remove_dir_all(repo.0.join("talk/assets")).unwrap();
        discard_file(&repo.deck(), "assets/a.png").unwrap();
        assert_eq!(read(&repo, "talk/assets/a.png"), "old");
    }

    #[test]
    fn discarding_never_deletes_a_new_file() {
        let repo = with_image();
        repo.write("talk/notes.txt", "mine");
        let error = discard_file(&repo.deck(), "notes.txt").unwrap_err();
        assert!(error.to_string().contains("is new"), "{error}");
        stage_file(&repo.deck(), "notes.txt").unwrap();
        assert!(discard_file(&repo.deck(), "notes.txt").is_err());
        assert_eq!(read(&repo, "talk/notes.txt"), "mine");
        assert!(listed(&repo)[0].2, "still staged");
    }

    #[test]
    fn discarding_a_staged_new_file_that_is_gone_takes_it_out_of_the_index() {
        let repo = with_image();
        repo.write("talk/notes.txt", "x");
        stage_file(&repo.deck(), "notes.txt").unwrap();
        fs::remove_file(repo.0.join("talk/notes.txt")).unwrap();
        assert_eq!(listed(&repo), [("notes.txt".into(), Deleted, false, false)]);
        discard_file(&repo.deck(), "notes.txt").unwrap();
        assert_eq!(listed(&repo), []);
    }

    #[test]
    fn paths_that_lead_out_of_the_decks_folder_are_refused() {
        let repo = with_image();
        repo.write("secret.txt", "old");
        repo.commit("Secret");
        repo.write("secret.txt", "new");
        let outside = repo.0.join("secret.txt");
        let escapes = [
            "../secret.txt",
            "assets/../../secret.txt",
            "./../secret.txt",
            outside.to_str().unwrap(),
            "/etc/hosts",
            "C:\\secret.txt",
            "..\\secret.txt",
            "",
            ".",
        ];
        for path in escapes {
            for act in [stage_file, unstage_file, discard_file] {
                let error = act(&repo.deck(), path).unwrap_err().to_string();
                assert!(
                    error.contains("not in this deck's folder"),
                    "{path}: {error}"
                );
            }
        }
        assert_eq!(read(&repo, "secret.txt"), "new", "left as it was");
        assert_eq!(changes(&repo.deck()).unwrap().staged_files, 0);
        assert!(
            stage_file(&repo.deck(), "deck.html").is_err(),
            "nor the deck"
        );
    }

    #[test]
    fn a_path_is_a_file_not_a_pattern() {
        let repo = with_image();
        repo.write("talk/assets/b.png", "b");
        repo.write("talk/assets/[ab].png", "odd");
        stage_file(&repo.deck(), "assets/[ab].png").unwrap();
        let staged: Vec<_> = listed(&repo).into_iter().filter(|file| file.2).collect();
        assert_eq!(staged.len(), 1);
        assert_eq!(staged[0].0, "assets/[ab].png");
        assert!(stage_file(&repo.deck(), "assets/*.png").is_err());
    }
}
