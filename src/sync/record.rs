//! What the commits of the store say beside their files: the answers of the owner, and whether the
//! owner said "forget this" (D-24).

use std::path::Path;

use crate::check::answers::Answer;
use crate::page::files;
use crate::store::git::{self, Error};

/// One commit of the history.
pub(crate) struct Commit {
    pub(crate) id: String,
    pub(crate) parents: Vec<String>,
    /// The markdown files that the commit changes; none for a merge commit.
    pub(crate) changed: Vec<String>,
    /// The answers in the trailers, each with its item.
    pub(crate) answers: Vec<(Answer, String)>,
    /// Whether the owner said "forget this": the commit adds a line to `erased.md`.
    pub(crate) forgets: bool,
}

/// The commits of `range`, newest first.
pub(crate) fn commits(store: &Path, range: &str) -> Result<Vec<Commit>, Error> {
    let log = git::git_ok(
        store,
        // The options fix what the owner's git settings could change.
        [
            "-c",
            "core.quotePath=false",
            "-c",
            "log.showRoot=true",
            "-c",
            "trailer.separators=:",
            "log",
            "--diff-merges=off",
            "--no-renames",
            "--no-color",
            "--name-only",
            "--format=%x01%H%x00%P%x00%(trailers:only,unfold)%x00",
            range,
            "--",
        ],
    )?;
    let mut commits: Vec<Commit> = log.split('\u{1}').filter_map(read_commit).collect();
    find_forgetting(store, &mut commits)?;
    Ok(commits)
}

/// Marks the commits after which `erased.md` holds more topics than before. A corrected topic is no
/// "forget this", as `answers::forgets` counts it too.
fn find_forgetting(store: &Path, commits: &mut [Commit]) -> Result<(), Error> {
    let erasing = |commit: &&mut Commit| commit.changed.iter().any(|path| path == "erased.md");
    let mut found: Vec<&mut Commit> = commits.iter_mut().filter(erasing).collect();
    let objects: Vec<String> = found
        .iter()
        .flat_map(|commit| {
            // The first commit has no parent, and git holds no object with the name "none".
            let parent = commit.parents.first().map_or("none", String::as_str);
            [&commit.id, parent].map(|id| format!("{id}:erased.md"))
        })
        .collect();
    let topics: Vec<usize> = git::blobs(store, &objects)?
        .into_iter()
        .map(|bytes| {
            let text = git::text(&bytes.unwrap_or_default());
            text.lines().filter(|line| line.starts_with("- ")).count()
        })
        .collect();
    for (commit, topics) in found.iter_mut().zip(topics.chunks(2)) {
        commit.forgets = topics[0] > topics[1];
    }
    Ok(())
}

/// The answer and the item that a trailer of a save names.
fn trailer_answer(line: &str) -> Option<(Answer, String)> {
    let (key, value) = line.split_once(": ")?;
    let answers = [Answer::Yes, Answer::No, Answer::Withdraw];
    let answer = answers.into_iter().find(|answer| answer.trailer() == key)?;
    Some((answer, value.trim().to_owned()))
}

/// Reads one commit of the log: the id, the parents, the trailers, then the names of its files.
fn read_commit(chunk: &str) -> Option<Commit> {
    let mut fields = chunk.splitn(4, '\0');
    let id = fields.next()?.trim().to_owned();
    let parents = fields.next()?.split_whitespace();
    let parents = parents.map(str::to_owned).collect();
    let answers = fields.next()?.lines().filter_map(trailer_answer).collect();
    let changed = fields
        .next()?
        .lines()
        .filter(|path| files::is_markdown(Path::new(path)))
        .map(str::to_owned)
        .collect();
    Some(Commit {
        id,
        parents,
        changed,
        answers,
        forgets: false,
    })
}
