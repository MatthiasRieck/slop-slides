//! The files around a deck (its images and other attachments) that changed since the last
//! commit: which there are, whether the deck uses them, and staging, unstaging and discarding
//! one of them.

use std::collections::HashSet;
use std::path::{Component, Path};

use serde::Serialize;

use crate::error::{Error, Result};

use super::diff::Snapshot;
use super::process::{git, git_write, index_changes, split, unstaged_files, untracked};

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

/// The files around `dir`, other than the deck `name`, that differ from the last commit or are
/// new, in the order of their paths. `source` is the deck and `slides` are its slides.
pub(super) fn changed(
    dir: &Path,
    name: &str,
    source: &str,
    slides: &[Snapshot],
) -> Vec<FileChange> {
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
        .map(|(path, committed)| FileChange {
            status: match (dir.join(&path).symlink_metadata().is_ok(), committed) {
                (false, _) => FileStatus::Deleted,
                (true, true) => FileStatus::Modified,
                (true, false) => FileStatus::Added,
            },
            staged: !unstaged.contains(&path),
            used: source.contains(&path),
            slides: slides
                .iter()
                .filter(|slide| slide.markup.contains(&path))
                .map(|slide| slide.id.clone())
                .collect(),
            path,
        })
        .collect()
}

/// `path` as a file around the deck `file`: an error for the deck itself and for anything that
/// leads out of its folder.
fn around<'a>(file: &Path, path: &'a str) -> Result<&'a str> {
    let (_, name) = split(file)?;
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
    let committed = git(dir, &["cat-file", "-e", &format!("HEAD:./{path}")]).is_some();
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
    fn stage_all_takes_the_used_files_and_leaves_the_others() {
        let repo = with_image();
        repo.write("talk/assets/a.png", "new");
        repo.write("talk/notes.txt", "x");
        stage_all(&repo.deck()).unwrap();
        assert_eq!(
            listed(&repo),
            [
                ("assets/a.png".into(), Modified, true, true),
                ("notes.txt".into(), Added, false, false),
            ]
        );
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
