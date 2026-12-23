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
    /// that is joined to others with `+` is only a part of a name, and left out.
    pub fn scene_files(&self) -> Vec<(String, String)> {
        let mut found = Vec::new();
        for (name, text) in &self.files {
            for (at, line) in text.lines().enumerate() {
                for (col, file) in texts_in(line) {
                    let (before, after) = (&line[..col], &line[col + file.len() + 2..]);
                    let part =
                        before.trim_end().ends_with('+') || after.trim_start().starts_with('+');
                    if file.ends_with(".scene") && !part {
                        let col = before.chars().count() + 1;
                        found.push((format!("{name}:{}:{col}", at + 1), file.to_string()));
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

    /// The texts in the rules. A rule can work out which action it asks for,
    /// and that is always one of these.
    pub(crate) fn texts(&self) -> Vec<String> {
        let texts = |(_, text): &(String, String)| {
            let texts = text.split('"').skip(1).step_by(2);
            texts.map(String::from).collect::<Vec<_>>()
        };
        self.files.iter().flat_map(texts).collect()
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
        assert_eq!(source.texts(), ["b"]);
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
                    b.next = \"l\" + n + \".scene\"\n  c.color = #00ff00 g(\"\\\"é\", \"b.scene\")\n";
        let source = Source {
            files: vec![("main.na".into(), text.into())],
            renamed: vec![],
            older: false,
        };
        let found = [
            ("main.na:2:12", "levels/two.scene"),
            ("main.na:6:30", "b.scene"),
        ];
        assert_eq!(
            source.scene_files(),
            found.map(|(a, b)| (a.into(), b.into()))
        );
    }
}
