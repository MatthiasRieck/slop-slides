//! Template sources: places other than the app and `~/.slopslides/templates` that templates
//! come from, named in the settings (`templateSources`). A source is a folder, read where it
//! is, or a git repository, cloned into `~/.slopslides/template-sources/<key>` and brought up
//! to date from there ([`sync`]): whoever keeps the repository changes a template once, and
//! every deck made from it afterwards takes the new version.
//!
//! Either holds templates the way `~/.slopslides/templates` does, one `<id>/deck.html` per
//! template, or is one template itself, with `deck.html` at its top.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use crate::error::{Error, Result};
use crate::git;
use crate::html;

/// The folder in `~/.slopslides` the repositories are cloned into.
const CLONES_DIR: &str = "template-sources";

/// How long a clone or a fetch may take. Past it the copy there is stays in use.
const GIT_LIMIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A folder on this computer, by its full path.
    Folder(PathBuf),
    /// A git repository, and the branch to follow when it is not the repository's own.
    Repo { url: String, branch: Option<String> },
}

/// What `host:path` names a repository on another computer by, the way `git@host:me/repo.git`
/// does. A drive letter is no host.
fn is_scp_like(spec: &str) -> bool {
    spec.split_once(':').is_some_and(|(host, path)| {
        host.len() > 1 && !host.contains(['/', '\\']) && !path.is_empty()
    })
}

/// The source `spec` names: a folder's full path, or a repository's URL (`https://…`,
/// `ssh://…`, `file://…`, `git@host:path`), with `#branch` after it to follow a branch.
pub fn parse(spec: &str) -> Result<Source> {
    let spec = spec.trim();
    // Nothing git would take for an option.
    if spec.is_empty() || spec.starts_with('-') {
        return Err(not_a_source(spec));
    }
    if Path::new(spec).is_absolute() {
        return Ok(Source::Folder(PathBuf::from(spec)));
    }
    if !spec.contains("://") && !is_scp_like(spec) {
        return Err(not_a_source(spec));
    }
    let (url, branch) = match spec.rsplit_once('#') {
        Some((url, branch)) => (url, Some(branch)),
        None => (spec, None),
    };
    if url.is_empty() || branch.is_some_and(|b| b.is_empty() || b.starts_with('-')) {
        return Err(not_a_source(spec));
    }
    Ok(Source::Repo {
        url: url.to_string(),
        branch: branch.map(str::to_string),
    })
}

fn not_a_source(spec: &str) -> Error {
    Error::msg(format!(
        "A template source is a folder's full path or a git repository's URL, which \
         \"{spec}\" is not."
    ))
}

impl Source {
    /// What the source is called: its folder, or the repository without `.git`. The id of the
    /// template a source is when it holds `deck.html` itself.
    pub fn name(&self) -> String {
        let last = |text: &str| {
            text.trim_end_matches(['/', '\\'])
                .rsplit(['/', '\\', ':'])
                .next()
                .unwrap_or_default()
                .to_string()
        };
        match self {
            Source::Folder(dir) => last(&dir.to_string_lossy()),
            Source::Repo { url, .. } => {
                let name = last(url);
                name.strip_suffix(".git").unwrap_or(&name).to_string()
            }
        }
    }

    /// Where the source's templates are read: the folder itself, or the repository's clone in
    /// `home` (`~/.slopslides`), which is there once [`sync`] made it.
    pub fn dir(&self, home: &Path) -> PathBuf {
        match self {
            Source::Folder(dir) => dir.clone(),
            Source::Repo { url, branch } => {
                let spec = format!("{url}#{}", branch.as_deref().unwrap_or_default());
                let hash = format!("{:x}", Sha256::digest(spec.as_bytes()));
                let name = html::slugify(&self.name());
                home.join(CLONES_DIR)
                    .join(format!("{name}-{}", &hash[..12]))
            }
        }
    }
}

/// When each clone was last brought up to date, and what went wrong then. Held while git
/// runs: two windows asking at once wait for one fetch, not two in one folder.
static SYNCED: LazyLock<Mutex<HashMap<PathBuf, Synced>>> = LazyLock::new(Mutex::default);

/// When a clone was asked last, and what went wrong then.
type Synced = (Instant, Option<String>);

/// Brings the source `spec` up to date: a repository is cloned into `home`, or its clone
/// takes what the repository has now; a folder only has to be there. A clone brought up to
/// date less than `max_age` ago is left as it is, with what was said then. When the repository
/// cannot be reached, the clone stays as it was and is still read.
pub fn sync(home: &Path, spec: &str, max_age: Option<Duration>) -> Result<()> {
    let source = parse(spec)?;
    let dir = source.dir(home);
    let Source::Repo { url, branch } = &source else {
        return match dir.is_dir() {
            true => Ok(()),
            false => Err(Error::msg(format!("{} is not a folder.", dir.display()))),
        };
    };
    let mut synced = SYNCED.lock().unwrap_or_else(|e| e.into_inner());
    if let (Some(max_age), Some((at, said))) = (max_age, synced.get(&dir)) {
        if at.elapsed() < max_age {
            return said.clone().map_or(Ok(()), |said| Err(Error::msg(said)));
        }
    }
    let result = match dir.join(".git").exists() {
        true => update(&dir, branch.as_deref()),
        false => clone(&dir, url, branch.as_deref()),
    };
    let said = result.as_ref().err().map(|e| e.to_string());
    synced.insert(dir, (Instant::now(), said));
    result
}

/// Clones `url` into `dir`: next to it first, so that `dir` is never half a repository.
fn clone(dir: &Path, url: &str, branch: Option<&str>) -> Result<()> {
    let parent = dir.parent().expect("a clone is in the clones' folder");
    fs::create_dir_all(parent)?;
    let draft = parent.join(format!(".new-{}", uuid::Uuid::new_v4()));
    let draft_arg = draft.to_string_lossy();
    let mut args = vec!["clone", "--quiet", "--depth", "1", "--no-tags"];
    if let Some(branch) = branch {
        args.extend(["--branch", branch]);
    }
    args.extend(["--", url, &draft_arg]);
    let made = git::git_remote(parent, &args, GIT_LIMIT).and_then(|()| {
        if dir.exists() {
            fs::remove_dir_all(dir)?;
        }
        Ok(fs::rename(&draft, dir)?)
    });
    if made.is_err() {
        let _ = fs::remove_dir_all(&draft);
    }
    made
}

/// Gives the clone in `dir` what its repository has now, whatever happened to its history.
fn update(dir: &Path, branch: Option<&str>) -> Result<()> {
    let from = branch.unwrap_or("HEAD");
    let fetch = [
        "fetch",
        "--quiet",
        "--depth",
        "1",
        "--no-tags",
        "origin",
        from,
    ];
    git::git_remote(dir, &fetch, GIT_LIMIT)?;
    git::git_remote(
        dir,
        &["reset", "--quiet", "--hard", "FETCH_HEAD"],
        GIT_LIMIT,
    )
}

#[cfg(test)]
pub(crate) mod tests {
    use std::process::Command;

    use super::*;
    use crate::test_support::TempDir;

    fn run(dir: &Path, args: &[&str]) {
        let done = Command::new("git")
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(done.status.success(), "git {args:?}: {done:?}");
    }

    /// Commits everything in the repository `dir`, which it makes of the folder first.
    pub(crate) fn commit(dir: &Path, message: &str) {
        if !dir.join(".git").exists() {
            run(dir, &["init", "--quiet", "--initial-branch", "main"]);
        }
        run(dir, &["add", "-A"]);
        let identity = ["-c", "user.name=T", "-c", "user.email=t@example.com"];
        let commit = ["commit", "--quiet", "--no-gpg-sign", "-m", message];
        run(dir, &[&identity[..], &commit[..]].concat());
    }

    pub(crate) fn file_url(dir: &Path) -> String {
        // `file:///C:/…` on Windows, where a path does not start with the slash.
        let path = dir.to_string_lossy().replace('\\', "/");
        format!("file:///{}", path.trim_start_matches('/'))
    }

    #[test]
    fn tells_folders_from_repositories() {
        let folder = std::env::temp_dir().join("my templates");
        assert_eq!(
            parse(&format!("  {}  ", folder.display())).unwrap(),
            Source::Folder(folder.clone())
        );
        let repo = |url: &str, branch: Option<&str>| Source::Repo {
            url: url.into(),
            branch: branch.map(String::from),
        };
        for url in [
            "https://github.com/acme/templates.git",
            "ssh://git@example.com/acme/templates",
            "git@github.com:acme/templates.git",
            "file:///srv/templates",
        ] {
            assert_eq!(parse(url).unwrap(), repo(url, None), "{url}");
        }
        assert_eq!(
            parse("https://example.com/t.git#brand-2026").unwrap(),
            repo("https://example.com/t.git", Some("brand-2026"))
        );
        for bad in [
            "",
            "  ",
            "templates",
            "./templates",
            "--upload-pack=x",
            "https://example.com/t.git#",
            "https://example.com/t.git#-x",
            "#main",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn names_a_source_and_gives_each_repository_its_own_clone() {
        assert_eq!(
            parse("https://github.com/acme/Brand-Decks.git/")
                .unwrap()
                .name(),
            "Brand-Decks"
        );
        assert_eq!(parse("git@host:templates.git").unwrap().name(), "templates");
        let folder = std::env::temp_dir().join("shared").join("Team Decks");
        let source = parse(&folder.to_string_lossy()).unwrap();
        assert_eq!(source.name(), "Team Decks");

        let home = Path::new("/home/.slopslides");
        assert_eq!(source.dir(home), folder, "a folder is read where it is");
        let dir = |spec: &str| parse(spec).unwrap().dir(home);
        let main = dir("https://github.com/acme/Brand-Decks.git");
        assert!(main.starts_with(home.join(CLONES_DIR)));
        let name = main.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("brand-decks-"), "{name}");
        assert_eq!(main, dir("https://github.com/acme/Brand-Decks.git"));
        assert_ne!(main, dir("https://github.com/acme/Brand-Decks.git#next"));
        assert_ne!(main, dir("https://github.com/other/Brand-Decks.git"));
    }

    #[test]
    fn a_folder_only_has_to_be_there() {
        let home = TempDir::new("sources-home");
        let folder = TempDir::new("sources-folder");
        assert!(sync(&home, &folder.to_string_lossy(), None).is_ok());
        let missing = folder.join("missing");
        let error = sync(&home, &missing.to_string_lossy(), None).unwrap_err();
        assert!(error.to_string().contains("is not a folder"), "{error}");
        assert!(!home.join(CLONES_DIR).exists(), "nothing is copied");
    }

    #[test]
    fn clones_a_repository_and_takes_its_later_commits() {
        let home = TempDir::new("sources-home");
        let origin = TempDir::new("sources-origin");
        origin.write("brand/deck.html", "one");
        commit(&origin, "one");
        let url = file_url(&origin);
        let dir = parse(&url).unwrap().dir(&home);
        let read = || fs::read_to_string(dir.join("brand/deck.html")).unwrap();

        sync(&home, &url, None).unwrap();
        assert_eq!(read(), "one");

        origin.write("brand/deck.html", "two");
        origin.write("extra/deck.html", "new");
        commit(&origin, "two");
        sync(&home, &url, Some(Duration::from_secs(3600))).unwrap();
        assert_eq!(read(), "one", "brought up to date a moment ago");
        sync(&home, &url, None).unwrap();
        assert_eq!(read(), "two");
        assert!(dir.join("extra/deck.html").is_file());

        // The repository's history rewritten: the clone still ends as the repository is.
        fs::remove_dir_all(origin.join(".git")).unwrap();
        fs::remove_dir_all(origin.join("extra")).unwrap();
        origin.write("brand/deck.html", "three");
        commit(&origin, "again");
        sync(&home, &url, None).unwrap();
        assert_eq!(read(), "three");
        assert!(!dir.join("extra").exists());
    }

    #[test]
    fn follows_a_branch() {
        let home = TempDir::new("sources-home");
        let origin = TempDir::new("sources-origin");
        origin.write("deck.html", "main");
        commit(&origin, "main");
        run(&origin, &["checkout", "--quiet", "-b", "next"]);
        origin.write("deck.html", "next");
        commit(&origin, "next");
        run(&origin, &["checkout", "--quiet", "main"]);

        let spec = format!("{}#next", file_url(&origin));
        let dir = parse(&spec).unwrap().dir(&home);
        sync(&home, &spec, None).unwrap();
        assert_eq!(fs::read_to_string(dir.join("deck.html")).unwrap(), "next");

        run(&origin, &["checkout", "--quiet", "next"]);
        origin.write("deck.html", "next, later");
        commit(&origin, "later");
        run(&origin, &["checkout", "--quiet", "main"]);
        sync(&home, &spec, None).unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("deck.html")).unwrap(),
            "next, later"
        );
    }

    #[test]
    fn a_repository_out_of_reach_leaves_the_clone_in_use() {
        let home = TempDir::new("sources-home");
        let origin = TempDir::new("sources-origin");
        origin.write("deck.html", "kept");
        commit(&origin, "one");
        let url = file_url(&origin);
        let dir = parse(&url).unwrap().dir(&home);
        sync(&home, &url, None).unwrap();

        fs::remove_dir_all(origin.join(".git")).unwrap();
        assert!(sync(&home, &url, None).is_err());
        assert_eq!(fs::read_to_string(dir.join("deck.html")).unwrap(), "kept");
        let again = sync(&home, &url, Some(Duration::from_secs(3600)));
        assert!(
            again.is_err(),
            "what went wrong is said again, without asking"
        );

        // Never reached at all: nothing is left behind.
        let gone = file_url(&origin.join("nowhere"));
        assert!(sync(&home, &gone, None).is_err());
        assert!(!parse(&gone).unwrap().dir(&home).exists());
        let left: Vec<_> = fs::read_dir(home.join(CLONES_DIR))
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left.len(), 1, "{left:?}");
    }
}
