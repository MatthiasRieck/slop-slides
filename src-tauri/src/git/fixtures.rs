//! What the tests of version control share: decks, and a repository to keep them in.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use crate::test_support::TempDir;

pub(super) fn deck(slides: &[&str]) -> String {
    deck_styled("red", slides)
}

pub(super) fn deck_styled(color: &str, slides: &[&str]) -> String {
    let slides: Vec<String> = slides
        .iter()
        .map(|slide| match slide.split_once('=') {
            Some((id, text)) => {
                format!("<section class=\"slide\" id=\"{id}\"><h1>{text}</h1></section>")
            }
            None => format!("<section class=\"slide\"><h1>{slide}</h1></section>"),
        })
        .collect();
    format!(
        "<!DOCTYPE html><html><head><title>Talk</title><style>h1 {{ color: {color} }}</style></head>\n<body><main class=\"deck\">\n{}\n</main></body></html>\n",
        slides.join("\n")
    )
}

/// A folder with a git repository in it, with the repository's commits made by a fixed person.
pub(super) struct Repo(pub(super) TempDir);

impl Repo {
    pub(super) fn new() -> Self {
        let root = TempDir::new("git");
        fs::create_dir_all(root.join("talk/assets")).unwrap();
        let repo = Self(root);
        repo.run(&["init", "-q"]);
        // `commit` goes by the repository's identity, and CI machines have none of their own.
        repo.run(&["config", "user.name", "Test"]);
        repo.run(&["config", "user.email", "test@example.com"]);
        repo
    }

    pub(super) fn run(&self, args: &[&str]) {
        let base = ["-c", "user.name=Test", "-c", "user.email=test@example.com"];
        let out = Command::new("git")
            .args(base)
            .args(args)
            .current_dir(&self.0)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    pub(super) fn commit(&self, subject: &str) {
        self.run(&["add", "-A"]);
        self.run(&["commit", "-q", "-m", subject]);
    }

    pub(super) fn write(&self, path: &str, text: &str) {
        fs::write(self.0.join(path), text).unwrap();
    }

    pub(super) fn deck(&self) -> PathBuf {
        self.0.join("talk/deck.html")
    }
}
