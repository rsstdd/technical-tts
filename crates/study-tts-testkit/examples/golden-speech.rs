//! Reviews the golden technical-speech corpus, and approves it when told to.
//!
//! ```text
//! cargo run --package study-tts-testkit --example golden-speech
//! cargo run --package study-tts-testkit --example golden-speech -- --approve
//! ```
//!
//! The first prints each case whose speech changed and fails if any did. The
//! second prints the same and then rewrites the corpus. Approval is an argument
//! rather than an environment variable, so nothing a test run inherits can
//! grant it. `docs/testing/TEST-STRATEGY.md` §Failure policy says what an
//! approval owes its reviewer.

use std::{env, error::Error, fs};

use study_tts_testkit::{GOLDEN_SPEECH_PATH, review_golden_speech};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = env::args().skip(1).collect();
    let approving = match arguments.as_slice() {
        [] => false,
        [only] if only == "--approve" => true,
        _ => return Err("the only argument is `--approve`".into()),
    };
    let corpus = fs::read_to_string(GOLDEN_SPEECH_PATH)?;
    let review = review_golden_speech(&corpus)?;

    if review.current == corpus {
        println!("the corpus matches what is spoken now");
        return Ok(());
    }
    if review.diff.is_empty() {
        println!("only the layout of the corpus differs");
    }
    print!("{}", review.diff);
    if !approving {
        return Err("speech differs from the approved corpus; nothing was written".into());
    }
    fs::write(GOLDEN_SPEECH_PATH, review.current)?;
    println!("approved {GOLDEN_SPEECH_PATH}");
    Ok(())
}
