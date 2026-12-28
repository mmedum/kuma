//! `kuma sync`: joins the saves of other machines, and settles what both sides changed.

use std::path::Path;
use std::process::ExitCode;

use crate::commands::output::{HELD, fail, name_undone, print_pull, sync_code, sync_note};
use crate::store::location::{self, Env};
use crate::sync::join::Side;
use crate::sync::pull::{self, Pull, Sync};
use crate::sync::settle::Question;

/// Prints each open question, or what became of the sync.
pub(crate) fn run(
    flag: Option<&Path>,
    env: &Env,
    this: Vec<String>,
    other: Vec<String>,
    correct: bool,
) -> ExitCode {
    let store = match location::open(flag, env) {
        Ok(store) => store,
        Err(error) => return fail("kuma sync", &error.to_string()),
    };
    if let Some(key) = this.iter().find(|key| other.contains(key)) {
        return fail("kuma sync", &format!("{key} has two answers; give one"));
    }
    let answers: Vec<(Side, String)> = this
        .into_iter()
        .map(|key| (Side::This, key))
        .chain(other.into_iter().map(|key| (Side::Other, key)))
        .collect();
    let code = match pull::settle(&store, &answers, correct) {
        Ok(Pull {
            sync,
            found,
            questions,
            renamed,
            can_hold,
        }) => {
            print_pull(&found, &renamed, &sync);
            if let Sync::Unsettled(message) = &sync {
                print_questions(&questions);
                let next = if can_hold {
                    // The join forgot the answers, because it broke a rule.
                    let answers = questions.iter().filter_map(|question| {
                        Some(format!(" {} {}", question.answer?.option(), question.key))
                    });
                    format!(
                        "; run kuma sync{} --correct to correct the joined files in the store",
                        answers.collect::<String>()
                    )
                } else {
                    String::new()
                };
                eprintln!(
                    "kuma sync: {message}; nothing was pushed, the commits stay local and the store folder did not change{next}"
                );
                ExitCode::from(1)
            } else if sync == Sync::Held {
                eprintln!("kuma sync: {HELD}");
                ExitCode::from(1)
            } else {
                eprintln!("kuma sync: done{}", sync_note(&sync));
                sync_code(&sync)
            }
        }
        Err(error) => fail("kuma sync", &error.to_string()),
    };
    name_undone("kuma sync", &store);
    code
}

/// Prints each question of a merge that waits for an answer.
fn print_questions(questions: &[Question]) {
    for question in questions.iter().filter(|q| q.answer.is_none()) {
        println!(
            "{}: both machines changed {}; keep one version with kuma sync --this {key} or kuma sync --other {key}",
            question.path.display(),
            question.part,
            key = question.key
        );
        for note in &question.notes {
            println!("  {note}");
        }
        for (whose, text) in [("this", &question.this), ("the other", &question.other)] {
            println!("  The version of {whose} machine:");
            if text.is_empty() {
                println!("    (nothing)");
            }
            // The indent keeps a line of the text from looking like a line of kuma.
            for line in text.lines() {
                println!("    {line}");
            }
        }
    }
}
