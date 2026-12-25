//! Gets things ready while a game plays: reads its files, and compiles what the graphics card
//! runs. Each is there long before it shows for the first time, so that no frame has to wait.
//!
//! What isn't there yet lies in a [`Slot`]. Whoever comes first fills it, so nothing is made twice
//! and the first frame can wait for exactly what it needs.
//!
//! A browser has no threads for this. There, everything is made before the first frame.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Something that may still be on its way.
pub(crate) type Slot<T> = Arc<OnceLock<T>>;

/// How many bytes of images, and of model files, are read before anything asks for them. The rest
/// is read when it's needed.
const MOST: u64 = if cfg!(target_arch = "wasm32") {
    64 << 20
} else {
    256 << 20
};

/// What is left of [`MOST`].
#[derive(Clone)]
pub(crate) struct Budget(Arc<AtomicU64>);

impl Budget {
    pub fn new() -> Budget {
        Budget(Arc::new(AtomicU64::new(MOST)))
    }

    /// Whether there was room for `bytes` more.
    pub fn take(&self, bytes: u64) -> bool {
        let less = |left: u64| left.checked_sub(bytes);
        let order = Ordering::Relaxed;
        self.0.try_update(order, order, less).is_ok()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod threads {
    use std::collections::VecDeque;
    use std::sync::{Arc, Condvar, Mutex, MutexGuard};

    pub(crate) type Job = Box<dyn FnOnce() + Send>;

    #[derive(Default)]
    struct Jobs {
        /// What a frame waits for, and what may be needed later.
        now: VecDeque<Job>,
        later: VecDeque<Job>,
        over: bool,
    }

    #[derive(Default)]
    struct Shared {
        jobs: Mutex<Jobs>,
        more: Condvar,
    }

    impl Shared {
        fn jobs(&self) -> MutexGuard<'_, Jobs> {
            self.jobs.lock().unwrap_or_else(|e| e.into_inner())
        }
    }

    /// Where jobs go. Jobs can add more of them.
    #[derive(Clone)]
    pub(crate) struct Queue(Option<Arc<Shared>>);

    impl Queue {
        /// Does a job soon, before those for later.
        pub fn now(&self, job: Job) {
            self.add(job, true);
        }

        /// Does a job after all others, or right away if there are no threads.
        pub fn later(&self, job: Job) {
            self.add(job, false);
        }

        fn add(&self, job: Job, now: bool) {
            let Some(shared) = &self.0 else {
                return job();
            };
            let mut jobs = shared.jobs();
            match now {
                _ if jobs.over => return,
                true => jobs.now.push_back(job),
                false => jobs.later.push_back(job),
            }
            drop(jobs);
            shared.more.notify_one();
        }

        /// The same without threads: every job is done at once.
        pub fn at_once() -> Queue {
            Queue(None)
        }

        pub fn waits(&self) -> bool {
            self.0.is_none()
        }
    }

    /// The threads. They end with this.
    pub(crate) struct Workers {
        pub queue: Queue,
        threads: Vec<std::thread::JoinHandle<()>>,
    }

    impl Workers {
        pub fn start() -> Workers {
            let shared = Arc::<Shared>::default();
            // One is left for the game. More than two would only compete with it.
            let cores = std::thread::available_parallelism().map_or(1, usize::from);
            let start = |i| {
                let shared = shared.clone();
                std::thread::Builder::new()
                    .name(format!("ahead {i}"))
                    .spawn(move || work(&shared))
                    .ok()
            };
            let threads: Vec<_> = (0..(cores - 1).clamp(1, 2)).filter_map(start).collect();
            Workers {
                queue: Queue((!threads.is_empty()).then_some(shared)),
                threads,
            }
        }
    }

    impl Drop for Workers {
        fn drop(&mut self) {
            if let Queue(Some(shared)) = &self.queue {
                let mut jobs = shared.jobs();
                jobs.over = true;
                let left = (
                    std::mem::take(&mut jobs.now),
                    std::mem::take(&mut jobs.later),
                );
                drop(jobs);
                drop(left);
                shared.more.notify_all();
            }
            for t in self.threads.drain(..) {
                let _ = t.join();
            }
        }
    }

    fn work(shared: &Shared) {
        loop {
            let mut jobs = shared.jobs();
            let job = loop {
                if jobs.over {
                    return;
                }
                if let Some(job) = jobs.now.pop_front().or_else(|| jobs.later.pop_front()) {
                    break job;
                }
                jobs = shared.more.wait(jobs).unwrap_or_else(|e| e.into_inner());
            };
            drop(jobs);
            // A job that failed leaves its slot empty. The others go on.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod threads {
    pub(crate) type Job = Box<dyn FnOnce()>;

    /// Does every job at once.
    #[derive(Clone)]
    pub(crate) struct Queue;

    impl Queue {
        pub fn now(&self, job: Job) {
            job();
        }
        pub fn later(&self, job: Job) {
            job();
        }
        pub fn at_once() -> Queue {
            Queue
        }
        pub fn waits(&self) -> bool {
            true
        }
    }

    pub(crate) struct Workers {
        pub queue: Queue,
    }

    impl Workers {
        pub fn start() -> Workers {
            Workers { queue: Queue }
        }
    }
}

pub(crate) use threads::{Queue, Workers};

/// What a game has in its folder, or built in.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Found {
    pub fonts: Vec<PathBuf>,
    pub images: Vec<PathBuf>,
    pub models: Vec<PathBuf>,
    /// Whether a scene or its code names a 3D camera, and post effects.
    pub space: bool,
    pub post: bool,
}

/// Folders and files looked at, at most, in case the folder isn't only a game's.
const LOOK_AT: usize = 20_000;

impl Found {
    /// Paths are as a frame has them: `dir`, joined with what a scene calls the file.
    pub fn in_folder(dir: &Path) -> Found {
        let mut found = Found::default();
        let files = noir_core::files::built_in();
        for (name, bytes) in files {
            found.add(dir.join(name), || Some(bytes.to_vec()));
        }
        if !files.is_empty() {
            return found;
        }
        let mut folders = vec![PathBuf::new()];
        let mut looked = 0;
        while let Some(folder) = folders.pop() {
            let here = match dir.join(&folder) {
                p if p.as_os_str().is_empty() => PathBuf::from("."),
                p => p,
            };
            let mut entries: Vec<_> = std::fs::read_dir(here)
                .into_iter()
                .flatten()
                .flatten()
                .collect();
            entries.sort_by_key(|e| e.file_name());
            for entry in entries {
                looked += 1;
                if looked > LOOK_AT {
                    return found;
                }
                let name = entry.file_name();
                let skip = ["target", "dist", "golden", "build"]
                    .iter()
                    .any(|n| name == *n)
                    || name.to_string_lossy().starts_with('.');
                match entry.file_type() {
                    Ok(t) if t.is_dir() && !skip => folders.push(folder.join(name)),
                    Ok(t) if t.is_file() => {
                        let path = dir.join(folder.join(name));
                        found.add(path.clone(), || std::fs::read(path).ok());
                    }
                    _ => {}
                }
            }
        }
        found
    }

    fn add(&mut self, path: PathBuf, read: impl FnOnce() -> Option<Vec<u8>>) {
        let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        match kind.to_ascii_lowercase().as_str() {
            "ttf" | "otf" => self.fonts.push(path),
            "png" => self.images.push(path),
            "glb" | "gltf" => self.models.push(path),
            "scene" | "na" | "rs" if !(self.space && self.post) => {
                let text = read().unwrap_or_default();
                let text = String::from_utf8_lossy(&text);
                self.space |= text.contains("Camera3d");
                let post = |l: &str| l.trim_start().starts_with("Post");
                self.post |=
                    text.lines().any(post) || text.contains("Post {") || text.contains("Post(");
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_games_files_are_found_by_the_names_that_scenes_use() {
        let dir = std::env::temp_dir().join(format!("noir-ahead-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("art/deep")).unwrap();
        std::fs::create_dir_all(dir.join("dist")).unwrap();
        for (name, text) in [
            (
                "main.scene",
                "noir-scene 1\n[c]\nCamera3d y=2\nPost bloom=1\n",
            ),
            ("art/deep/a.PNG", ""),
            ("dist/b.png", ""),
            ("title.ttf", ""),
            ("art/c.glb", ""),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let found = Found::in_folder(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let want = Found {
            fonts: vec![dir.join("title.ttf")],
            images: vec![dir.join("art/deep/a.PNG")],
            models: vec![dir.join("art/c.glb")],
            space: true,
            post: true,
        };
        assert_eq!(found, want);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn urgent_jobs_come_first_and_a_broken_one_stops_nothing() {
        let workers = Workers::start();
        let (send, done) = std::sync::mpsc::channel();
        for i in 0..50 {
            let send = send.clone();
            workers.queue.later(Box::new(move || {
                std::thread::sleep(std::time::Duration::from_millis(2));
                assert!(i != 1, "this one is meant to fail");
                send.send(i).unwrap();
            }));
        }
        workers.queue.now(Box::new(move || send.send(99).unwrap()));
        let order: Vec<i32> = done.iter().collect();
        assert_eq!(order.len(), 50);
        assert!(order.iter().position(|i| *i == 99) < Some(10), "{order:?}");
        // What is left is forgotten when the threads end.
        let slow = || std::thread::sleep(std::time::Duration::from_secs(60));
        let workers = Workers::start();
        workers.queue.later(Box::new(|| ()));
        drop(workers);
        let workers = Workers::start();
        let queue = workers.queue.clone();
        drop(workers);
        queue.later(Box::new(slow));
    }
}
