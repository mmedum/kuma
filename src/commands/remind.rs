//! `kuma hook own-note`: a hook of Claude Code, which reminds Claude to save after it wrote a note of its own.

use std::io;
use std::path::Path;
use std::process::ExitCode;

use serde::Deserialize;

use crate::store::location::{self, Env};

const REMINDER: &str = "This went into your own notes, which sessions in other folders do not see. \
If it holds a decision of the owner, something they declined, or another lasting statement, save it \
to Kuma too, now, with the skill kuma:memory. If it is only about how you should work or about the \
code itself, go on without a comment.";

/// What Claude Code tells a hook about a tool that ran.
#[derive(Deserialize)]
struct Call {
    /// Only a subagent has one.
    agent_id: Option<String>,
    tool_input: Input,
}

#[derive(Deserialize)]
struct Input {
    file_path: String,
}

/// Prints the reminder for the call on stdin. Without a store, or with a call that it cannot read,
/// it prints nothing, because Claude would see an error after each note.
pub(crate) fn run(flag: Option<&Path>, env: &Env) -> ExitCode {
    let due = location::open(flag, env).is_ok()
        && io::read_to_string(io::stdin()).is_ok_and(|call| is_due(&call));
    if due {
        let output = serde_json::json!({
            "hookSpecificOutput": {
                "hookEventName": "PostToolUse",
                "additionalContext": REMINDER,
            }
        });
        println!("{output}");
    }
    ExitCode::SUCCESS
}

/// Whether the main session wrote a note. The index `MEMORY.md` changes with each note, and only the
/// main session saves. `plugin/hooks/hooks.json` lets only files in the folder of the notes through.
fn is_due(call: &str) -> bool {
    serde_json::from_str::<Call>(call).is_ok_and(|call| {
        call.agent_id.is_none()
            && call.tool_input.file_path.rsplit(['/', '\\']).next() != Some("MEMORY.md")
    })
}
