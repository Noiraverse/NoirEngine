//! The files with a game's rules: the first one, and those that it uses.

use std::path::{Path, PathBuf};

/// A game's rules as they are on the disk.
#[derive(Clone, PartialEq)]
pub struct Source {
    /// Each file with its path from the game's folder, with `/` in it, and
    /// its text. The first is the one that the game plays by.
    pub(crate) files: Vec<(String, String)>,
    /// The files that had an older name, which is the second one here.
    pub(crate) renamed: Vec<(String, String)>,
    /// Whether they can be for an older Noira.
    pub(crate) older: bool,
}

/// Each text between quotes in a line of rules and where it starts, up to a comment.
fn texts_in(line: &str) -> Vec<(usize, &str)> {
    let mut found = Vec::new();
    let mut start = None;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match (start, c) {
            (Some(_), '\\') if !escaped => {
                escaped = true;
                continue;
            }
            (Some(from), '"') if !escaped => {
                found.push((from, &line[from + 1..i]));
                start = None;
            }
            (None, '"') => start = Some(i),
            // A color has no space after its `#`.
            (None, '#') if !line[i + 1..].starts_with(|c: char| c.is_ascii_hexdigit()) => break,
            _ => {}
        }
        escaped = false;
    }
    found
}

impl Source {
    /// Reads `file` in the folder `dir`, and all files after `use` in it and
    /// in those. `looked` gets every place where one of them is or could be,
    /// so that a new file or a change is noticed, also after a mistake.
    ///
    /// Noira decides which file a `use` means. This takes every file that it
    /// could be, because Noira only says which it was when all are right.
    pub fn read(dir: &Path, file: &str, looked: &mut Vec<PathBuf>) -> Result<Source, String> {
        Source::read_with(dir, file, looked, &[".na"])
    }

    /// Every text in the rules that names a scene file, after its file, line and column. A text
    /// that is joined to others with `+` is only a part of a name and left out, and so is one with
    /// values in it, such as `f"levels/{n}.scene"`.
    pub fn scene_files(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for (name, text) in &self.files {
            for (at, line) in text.lines().enumerate() {
                for (col, file) in texts_in(line) {
                    let (before, after) = (&line[..col], &line[col + file.len() + 2..]);
                    let part =
                        before.trim_end().ends_with('+') || after.trim_start().starts_with('+');
                    let filled = before.ends_with('f') && file.contains('{');
                    if file.ends_with(".scene") && !part && !filled {
                        let col = before.chars().count() + 1;
                        found.push((format!("{name}:{}:{col}", at + 1), file.to_string()));
                    }
                }
            }
        }
        found
    }

    /// Every word in the rules, those in texts and comments too.
    pub(crate) fn words(&self) -> std::collections::HashSet<&str> {
        let apart = |c: char| !c.is_alphanumeric() && c != '_';
        let texts = self.files.iter().map(|(_, text)| text);
        texts.flat_map(|text| text.split(apart)).collect()
    }

    /// Every text with values in it that makes the name of a scene file, such as
    /// `f"levels/{n}.scene"`, with its place and what stands before the first and after the last
    /// value.
    pub fn scene_file_patterns(&self) -> Vec<(String, String, String)> {
        let mut found = Vec::new();
        for (name, text) in &self.files {
            for (at, line) in text.lines().enumerate() {
                for (col, file) in texts_in(line) {
                    let before = &line[..col];
                    if let (true, Some(open), Some(close)) =
                        (before.ends_with('f'), file.find('{'), file.rfind('}'))
                        && close > open
                        && file.ends_with(".scene")
                    {
                        let place = format!("{name}:{}:{}", at + 1, before.chars().count());
                        found.push((place, file[..open].into(), file[close + 1..].into()));
                    }
                }
            }
        }
        found
    }

    /// Every text that stands as the first value of a call of one of these functions, with its file,
    /// line and column and the function. A function that the game made itself isn't meant.
    pub fn names_given(&self, functions: &[&'static str]) -> Vec<(String, &'static str, String)> {
        let own = |f: &str| {
            let head = format!("fn {f}(");
            let mut lines = self.files.iter().flat_map(|(_, text)| text.lines());
            lines.any(|l| l.starts_with(&head))
        };
        let functions: Vec<_> = functions.iter().filter(|f| !own(f)).collect();
        let mut found = Vec::new();
        for (file, text) in &self.files {
            for (at, line) in text.lines().enumerate() {
                for (col, name) in texts_in(line) {
                    let before = line[..col].trim_end();
                    let after = line[col + name.len() + 2..].trim_start();
                    let whole = |c: char| !c.is_alphanumeric() && c != '_' && c != '.';
                    let call = functions.iter().find(|f| {
                        let head = before.strip_suffix('(').and_then(|b| b.strip_suffix(**f));
                        head.is_some_and(|h| h.is_empty() || h.ends_with(whole))
                    });
                    if let Some(call) = call
                        && after.starts_with([',', ')'])
                    {
                        let col = line[..col].chars().count() + 1;
                        found.push((format!("{file}:{}:{col}", at + 1), **call, name.to_string()));
                    }
                }
            }
        }
        found
    }

    /// The same for `noir fix`. The files can be for an older Noira and end in
    /// `.noi` or `.noira`, and are called `.na` here.
    pub fn read_older(dir: &Path, file: &str) -> Result<Source, String> {
        let mut source = Source::read_with(dir, file, &mut vec![], &[".na", ".noi", ".noira"])?;
        source.older = true;
        for (name, _) in &mut source.files {
            if let Some((stem, "noi" | "noira")) = name.rsplit_once('.') {
                let new = format!("{stem}.na");
                source
                    .renamed
                    .push((new.clone(), std::mem::replace(name, new)));
            }
        }
        Ok(source)
    }

    fn read_with(
        dir: &Path,
        file: &str,
        looked: &mut Vec<PathBuf>,
        endings: &[&str],
    ) -> Result<Source, String> {
        let read = |name: &str| {
            let path = dir.join(name);
            std::fs::read_to_string(&path)
                .map_err(|e| format!("cannot read `{}`: {e}.", path.display()))
        };
        looked.push(dir.join(file));
        let mut files = vec![(file.to_string(), read(file)?)];
        let mut seen = vec![file.to_string()];
        let mut at = 0;
        while let Some((from, text)) = files.get(at) {
            let folder = from.rfind('/').map_or("", |i| &from[..=i]);
            let mut places = vec![];
            for name in used(text) {
                places.push(format!("{folder}{name}"));
                places.push(format!("libraries/{name}"));
                places.push(format!("libraries/{name}/{name}"));
            }
            for place in places {
                // One with a newer name takes the place of the others.
                for ending in endings {
                    let name = format!("{place}{ending}");
                    if seen.contains(&name) {
                        break;
                    }
                    let path = dir.join(&name);
                    let there = path.is_file();
                    if there {
                        files.push((name.clone(), read(&name)?));
                    }
                    looked.push(path);
                    seen.push(name);
                    if there {
                        break;
                    }
                }
            }
            at += 1;
        }
        Ok(Source {
            files,
            renamed: vec![],
            older: false,
        })
    }

    /// What messages call the first file.
    pub(crate) fn name(&self) -> &str {
        &self.files[0].0
    }

    /// Writes the files into `folder`, where Noira can read them.
    pub(crate) fn write(&self, folder: &Path) -> Result<(), String> {
        for (name, text) in &self.files {
            let path = folder.join(name);
            let made = path.parent().map_or(Ok(()), std::fs::create_dir_all);
            made.and_then(|()| std::fs::write(&path, text))
                .map_err(|e| format!("cannot write `{}`: {e}.", path.display()))?;
        }
        Ok(())
    }
}

/// The names after `use` in a file, without `noirengine`, which is no file.
fn used(text: &str) -> impl Iterator<Item = &str> {
    text.lines().filter_map(|line| {
        let rest = line.strip_prefix("use ")?;
        let name = rest.split('#').next()?.trim();
        let good = |c: char| c.is_alphanumeric() || c == '_';
        let file = !name.is_empty() && name != "noirengine" && name.chars().all(good);
        file.then_some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_found_through_others() {
        let dir = std::env::temp_dir().join(format!("noir-source-{}", std::process::id()));
        let files = [
            (
                "main.na",
                "use hud # the score\nuse patrol\nuse gone\nuse noirengine\n# use no\n",
            ),
            ("hud.na", "use main\n"),
            ("no.na", "\n"),
            ("libraries/patrol/patrol.na", "use steps\nuse math\n"),
            ("libraries/patrol/steps.na", "fn a()\n  say(\"b\")\n"),
            ("libraries/math.na", "use ../secret\n"),
        ];
        for (name, text) in files {
            let path = dir.join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let mut looked = vec![];
        let source = Source::read(&dir, "main.na", &mut looked).unwrap();
        let mut found: Vec<_> = source.files.iter().map(|(name, _)| &name[..]).collect();
        assert_eq!(found[0], "main.na");
        found.sort();
        let mut all: Vec<_> = files.iter().map(|(name, _)| *name).collect();
        all.retain(|name| *name != "no.na");
        all.sort();
        assert_eq!(found, all);
        for name in [
            "gone.na",
            "libraries/gone.na",
            "libraries/gone/gone.na",
            "hud.na",
        ] {
            assert!(looked.contains(&dir.join(name)), "{name}");
        }
        assert!(looked.iter().all(|p| !p.ends_with("secret.na")));
        assert!(looked.iter().all(|p| !p.ends_with("noirengine.na")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

#[cfg(test)]
mod scene_file_tests {
    use super::*;

    #[test]
    fn it_finds_whole_names_only() {
        let text = "on tick\n  g.next = \"levels/two.scene\"\n  # \"no.scene\"\n  a.color = #ffffff\n  \
                    b.next = \"l\" + n + \".scene\"\n  c.next = f\"l{n}.scene\"\n  c.color = #00ff00 g(\"\\\"é\", \"b.scene\")\n";
        let source = Source {
            files: vec![("main.na".into(), text.into())],
            renamed: vec![],
            older: false,
        };
        let found = [
            ("main.na:2:12", "levels/two.scene"),
            ("main.na:7:30", "b.scene"),
        ];
        assert_eq!(
            source.scene_files(),
            found.map(|(a, b)| (a.into(), b.into()))
        );
    }
}
