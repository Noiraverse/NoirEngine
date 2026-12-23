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
