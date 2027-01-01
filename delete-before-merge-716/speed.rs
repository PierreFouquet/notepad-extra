//! DELETE BEFORE THE MERGE (#716). README.md in this folder says how to run it.
//!
//! Goes through the files in the list FILES, each in its language. Prints how long syntect takes,
//! and a number that is the same only if every line gets the same scopes.
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::{Duration, Instant};
use syntect::parsing::ParseState;

#[test]
fn speed() {
    let set = notepad_syntax::syntax_set();
    let list = std::fs::read_to_string(std::env::var("FILES").unwrap()).unwrap();
    let files: Vec<_> = list
        .lines()
        .filter_map(|path| {
            let language = set.find_syntax_by_extension(path.rsplit('.').next()?)?;
            Some((language, std::fs::read_to_string(path).ok()?))
        })
        .collect();
    for _ in 0..4 {
        let (mut time, mut lines, mut same) = (Duration::ZERO, 0, DefaultHasher::new());
        for (language, text) in &files {
            let mut state = ParseState::new(language);
            for line in text.lines().filter(|line| line.len() < 1024) {
                let start = Instant::now();
                let changes = state.parse_line(line, set).unwrap();
                time += start.elapsed();
                lines += 1;
                format!("{changes:?}").hash(&mut same);
            }
        }
        println!("{} files, {lines} lines: {time:.2?}, {:x}", files.len(), same.finish());
    }
}
