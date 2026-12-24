//! Online play for two computers.
//!
//! Both run the whole game and send each other only their players' actions,
//! which works because the engine plays the same inputs out the same way
//! everywhere. An action happens a few frames after its key, on the same
//! frame on both sides, so there's time for it to cross the network. A side
//! that hasn't heard the other's actions for a frame waits. Every
//! [`HASH_EVERY`] frames they compare state hashes, to notice when the two
//! games stop matching.
//!
//! One TCP connection carries lines of text: a greeting and `ready HASH` to
//! start, then `in FRAME ACTION...`, `hash FRAME HASH` and `alive`. The other
//! side is a stranger, so its lines are short, only name its own player's
//! actions and must come in order; anything else ends the game.

use std::collections::{BTreeMap, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream, ToSocketAddrs, UdpSocket};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use noir_core::World;

/// Port used when an address names none.
pub const PORT: u16 = 7878;
/// Changes when two versions can't play together.
const PROTOCOL: u32 = 1;
/// How often, in frames, the two sides compare state hashes.
const HASH_EVERY: u64 = 60;
/// Longest line accepted, in bytes, so a stranger can't fill memory.
const MAX_LINE: usize = 8192;
/// Most actions one side may send for a frame.
const MAX_ACTIONS: usize = 64;
/// Furthest ahead of us the other side may send, in frames. It can really
/// only be a few ahead, since it waits for our actions too.
const AHEAD: u64 = 64;
/// How long the other computer has to answer while connecting.
const ANSWER: Duration = Duration::from_secs(5);
/// Silence after which the connection counts as lost. A paused or
/// minimized game still sends `alive`.
const SILENCE: Duration = Duration::from_secs(10);
/// Frames between a key and its action, at the least and most.
const DELAY: (u64, u64) = (2, 12);

/// How a game stands with the other computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// Both are playing.
    Playing,
    /// The other's actions haven't come for this long, in milliseconds.
    Waiting(u64),
    /// The other player quit or the connection broke.
    Left,
    /// The state hashes differ at this frame: the games no longer match.
    Drifted(u64),
}

/// What the other computer sent.
enum Msg {
    Actions(u64, Vec<String>),
    Hash(u64, u64),
}

/// A connection that has shaken hands on the seed, before the game loads.
pub struct Peer {
    stream: TcpStream,
    lines: BufReader<TcpStream>,
    /// This computer's player: 1 for the host, 2 for the guest.
    pub player: u8,
    /// The seed both games start from.
    pub seed: u64,
    delay: u64,
}

/// A game being played with another computer.
pub struct Online {
    stream: Arc<Mutex<TcpStream>>,
    from: Receiver<Msg>,
    pub player: u8,
    delay: u64,
    /// The next frame this side has yet to send actions for.
    next: u64,
    mine: VecDeque<(u64, Vec<String>)>,
    theirs: BTreeMap<u64, Vec<String>>,
    /// The next frame the other side has yet to send actions for.
    their_next: u64,
    /// State hashes one side has and the other hasn't sent yet.
    hashes: BTreeMap<u64, u64>,
    their_hashes: BTreeMap<u64, u64>,
    waiting: Option<Instant>,
    closed: bool,
    end: Option<Link>,
}

/// Splits `p2_up` into the player's number and `up`.
fn owner(action: &str) -> Option<(u8, &str)> {
    let (n, rest) = action.strip_prefix('p')?.split_once('_')?;
    Some((n.parse().ok()?, rest))
}

/// The action `player`'s computer means by `action`: its own version of
/// another player's (`p1_up` is `p2_up` for player 2), so either set of keys
/// plays. `None` if this player has no such action.
fn mine(action: &str, player: u8, actions: &[String]) -> Option<String> {
    let (name, up) = match action.strip_suffix(":up") {
        Some(n) => (n, ":up"),
        None => (action, ""),
    };
    // One mouse and one pair of sticks: the host's.
    if name.contains(':') {
        return (player == 1).then(|| action.to_string());
    }
    let Some((_, rest)) = owner(name) else {
        return Some(action.to_string());
    };
    let own = format!("p{player}_{rest}");
    actions.contains(&own).then(|| own + up)
}

/// Whether `player`'s computer may send `action`.
fn allowed(action: &str, player: u8, actions: &[String]) -> bool {
    mine(action, player, actions).as_deref() == Some(action)
        && (actions
            .iter()
            .any(|a| a == action.strip_suffix(":up").unwrap_or(action))
            || noir_core::input::parse_pointer(action).is_some()
            || noir_core::input::parse_stick(action).is_some()
            || noir_core::input::parse_look(action).is_some()
            || noir_core::ui::typed(action).is_some())
}

/// The binds that matter to `player`, for the touch controls.
pub fn own_binds(binds: &noir_core::input::Bindings, player: u8) -> noir_core::input::Bindings {
    binds
        .iter()
        .filter(|(a, _)| owner(a).is_none_or(|(n, _)| n == player))
        .cloned()
        .collect()
}

/// Whether two people can play a game with these actions.
pub fn for_two(actions: &[String]) -> Result<(), String> {
    let has = |n| {
        actions
            .iter()
            .any(|a| owner(a).is_some_and(|(p, _)| p == n))
    };
    if has(1) && has(2) {
        return Ok(());
    }
    Err(
        "this game isn't made for two players. Start its first player's actions with `p1_` and \
         the second's with `p2_`, such as `bind p1_up W` and `bind p2_up Up`."
            .into(),
    )
}

/// What both sides must share to start: the scene as loaded and its actions.
/// Game code can't be compared here; the state hashes catch it.
fn fingerprint(world: &World, actions: &[String]) -> u64 {
    let mut all: Vec<&str> = actions.iter().map(String::as_str).collect();
    all.sort_unstable();
    // FNV-1a.
    let start = world.state_hash() ^ world.frame();
    all.iter()
        .flat_map(|a| a.bytes().chain(*b" "))
        .fold(start, |h, b| {
            (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3)
        })
}

/// Reads `HOST:PORT`, `HOST` or `[IPv6]:PORT`.
pub fn parse_join(addr: &str) -> Result<Vec<SocketAddr>, String> {
    let found = addr
        .to_socket_addrs()
        .or_else(|_| (addr, PORT).to_socket_addrs())
        .map_err(|e| {
            format!("`--join` needs the host's address, such as 192.168.1.20:{PORT}, got `{addr}` ({e}).")
        })?;
    Ok(found.collect())
}

/// Opens `port` on every network of this computer.
pub fn listen(port: u16) -> Result<TcpListener, String> {
    TcpListener::bind(("0.0.0.0", port)).map_err(|e| {
        format!("cannot host on port {port}: {e}. Pick another port, or 0 for any free one.")
    })
}

/// This computer's address on its own network, to give the other player.
pub fn local_ip() -> Option<String> {
    // Connecting a UDP socket sends nothing; it only picks the way out.
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    Some(s.local_addr().ok()?.ip().to_string())
}

/// Reads one line that must be whole within `wait`, so a caller that sends
/// a byte now and then can't hold up the host.
fn line(r: &mut BufReader<TcpStream>, wait: Duration) -> Result<String, String> {
    let until = Instant::now() + wait;
    let mut buf = Vec::new();
    loop {
        let left = until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .ok_or("the other computer didn't answer in time.")?;
        let failed = |e| format!("the other computer didn't answer: {e}.");
        r.get_ref().set_read_timeout(Some(left)).map_err(failed)?;
        let got = r.fill_buf().map_err(failed)?;
        if got.is_empty() {
            return Err("the other computer closed the connection.".into());
        }
        let end = got.iter().position(|b| *b == b'\n');
        let n = end.unwrap_or(got.len());
        buf.extend_from_slice(&got[..n]);
        r.consume(end.map_or(n, |n| n + 1));
        if buf.len() > MAX_LINE {
            return Err("the other computer sent too much at once.".into());
        }
        if end.is_some() {
            return String::from_utf8(buf).map_err(|_| "it sent something that isn't text.".into());
        }
    }
}

fn say(s: &mut TcpStream, text: &str) -> Result<(), String> {
    s.write_all(format!("{text}\n").as_bytes())
        .map_err(|e| format!("the connection broke: {e}."))
}

/// [`say`] during play, when two threads write.
fn tell(s: &Mutex<TcpStream>, text: &str) -> bool {
    s.lock().is_ok_and(|mut s| say(&mut s, text).is_ok())
}

fn open(stream: TcpStream) -> Result<(TcpStream, BufReader<TcpStream>), String> {
    let set = || {
        // An accepted socket can inherit the listener's settings on some systems.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        stream.set_write_timeout(Some(ANSWER))?;
        stream.try_clone()
    };
    let lines = BufReader::new(set().map_err(|e| format!("cannot set up the connection: {e}."))?);
    Ok((stream, lines))
}

/// Waits for another computer to join. A caller that isn't NoirEngine is
/// dropped and the wait goes on; `dropped` hears why.
pub fn host(
    listener: &TcpListener,
    seed: u64,
    mut dropped: impl FnMut(&str),
) -> Result<Peer, String> {
    loop {
        let (stream, _) = listener
            .accept()
            .map_err(|e| format!("cannot wait for the other player: {e}."))?;
        match greet(stream, seed) {
            Ok(p) => return Ok(p),
            Err(e) => dropped(&e),
        }
    }
}

fn greet(stream: TcpStream, seed: u64) -> Result<Peer, String> {
    let (mut stream, mut lines) = open(stream)?;
    // The guest speaks first, so a web page or a port scan ends here.
    let hello = line(&mut lines, ANSWER)?;
    if hello != format!("noir-online {PROTOCOL}") {
        let _ = say(
            &mut stream,
            &format!("no the host runs another version of NoirEngine (protocol {PROTOCOL})."),
        );
        return Err("a caller wasn't this version of NoirEngine.".into());
    }
    // Three round trips; the slowest sets how late actions happen.
    let mut slowest = Duration::ZERO;
    for _ in 0..3 {
        let t = Instant::now();
        say(&mut stream, "echo")?;
        if line(&mut lines, ANSWER)? != "echo" {
            return Err("a caller didn't follow the protocol.".into());
        }
        slowest = slowest.max(t.elapsed());
    }
    let one_way = slowest.as_micros() as u64 / 2;
    let delay = (one_way.div_ceil(16_667) + 1).clamp(DELAY.0, DELAY.1);
    say(&mut stream, &format!("hello {seed} {delay}"))?;
    Ok(Peer {
        stream,
        lines,
        player: 1,
        seed,
        delay,
    })
}

/// Joins the game hosted at one of `addrs`.
pub fn join(addrs: &[SocketAddr]) -> Result<Peer, String> {
    let mut last = "no address found.".to_string();
    for a in addrs {
        match TcpStream::connect_timeout(a, ANSWER) {
            Ok(s) => return meet(s),
            Err(e) => {
                last = format!(
                    "cannot reach {a}: {e}. Is the other player hosting, and does their firewall let the port through?"
                )
            }
        }
    }
    Err(last)
}

fn meet(stream: TcpStream) -> Result<Peer, String> {
    let (mut stream, mut lines) = open(stream)?;
    say(&mut stream, &format!("noir-online {PROTOCOL}"))?;
    for _ in 0..8 {
        let l = line(&mut lines, ANSWER)?;
        if l == "echo" {
            say(&mut stream, "echo")?;
            continue;
        }
        if let Some(why) = l.strip_prefix("no ") {
            return Err(format!("the host said no: {why}"));
        }
        let mut w = l.split(' ');
        if let (Some("hello"), Some(Ok(seed)), Some(Ok(delay)), None) = (
            w.next(),
            w.next().map(str::parse),
            w.next().map(str::parse),
            w.next(),
        ) && (DELAY.0..=DELAY.1).contains(&delay)
        {
            return Ok(Peer {
                stream,
                lines,
                player: 2,
                seed,
                delay,
            });
        }
        break;
    }
    Err("the other computer isn't hosting a NoirEngine game.".into())
}

impl Peer {
    /// Checks that both computers loaded the same game, then starts play.
    pub fn start(mut self, world: &World, actions: &[String]) -> Result<Online, String> {
        for_two(actions)?;
        let own = format!("ready {:016x}", fingerprint(world, actions));
        say(&mut self.stream, &own)?;
        // Loading a big game can take a while.
        if line(&mut self.lines, Duration::from_secs(60))? != own {
            return Err(
                "the two computers have different versions of this game. Both need the \
                        same scene files and the same build."
                    .into(),
            );
        }
        let stream = Arc::new(Mutex::new(self.stream));
        let heart = stream.clone();
        std::thread::spawn(move || {
            while tell(&heart, "alive") {
                std::thread::sleep(Duration::from_secs(1));
            }
        });
        let (tx, from) = mpsc::sync_channel(1024);
        let (mut lines, other, actions) = (self.lines, 3 - self.player, actions.to_vec());
        std::thread::spawn(move || {
            // Any mistake in what it sends ends the game, like a lost connection.
            while let Ok(l) = line(&mut lines, SILENCE) {
                if l == "alive" {
                    continue;
                }
                let Some(m) = parse(&l, other, &actions) else {
                    break;
                };
                if tx.send(m).is_err() {
                    break;
                }
            }
        });
        let first = world.frame();
        Ok(Online {
            stream,
            from,
            player: self.player,
            delay: self.delay,
            next: first + self.delay,
            mine: (first..first + self.delay)
                .map(|f| (f, Vec::new()))
                .collect(),
            theirs: (first..first + self.delay)
                .map(|f| (f, Vec::new()))
                .collect(),
            their_next: first + self.delay,
            hashes: BTreeMap::new(),
            their_hashes: BTreeMap::new(),
            waiting: None,
            closed: false,
            end: None,
        })
    }
}

fn parse(l: &str, player: u8, actions: &[String]) -> Option<Msg> {
    let mut w = l.split(' ');
    match w.next()? {
        "in" => {
            let frame = w.next()?.parse().ok()?;
            let all: Vec<String> = w.map(String::from).collect();
            (all.len() <= MAX_ACTIONS && all.iter().all(|a| allowed(a, player, actions)))
                .then_some(Msg::Actions(frame, all))
        }
        "hash" => {
            let (frame, hash) = (w.next()?.parse().ok()?, w.next()?);
            Some(Msg::Hash(frame, u64::from_str_radix(hash, 16).ok()?))
        }
        _ => None,
    }
}

impl Online {
    /// Frames between a key and its action.
    pub fn delay(&self) -> u64 {
        self.delay
    }

    /// How things stand with the other computer.
    pub fn link(&self) -> Link {
        self.end.unwrap_or_else(|| {
            self.waiting.map_or(Link::Playing, |t| {
                Link::Waiting(t.elapsed().as_millis() as u64)
            })
        })
    }

    /// Sends what this player did, taken from `pending`, and returns both
    /// players' actions for `frame`. `None` means it can't be played yet:
    /// the other side's haven't come, or the game is over ([`Self::link`]).
    pub fn exchange(
        &mut self,
        frame: u64,
        pending: &mut Vec<String>,
        actions: &[String],
    ) -> Option<Vec<String>> {
        if self.end.is_some() {
            return None;
        }
        // Once per frame, however often it has to wait for the other side.
        if self.next == frame + self.delay {
            let mut own: Vec<String> = pending
                .drain(..)
                .filter_map(|a| mine(&a, self.player, actions))
                .collect();
            own.truncate(MAX_ACTIONS);
            let mut l = format!("in {}", self.next);
            for a in &own {
                l.push(' ');
                l.push_str(a);
            }
            // A broken connection shows below, once what did arrive is used up.
            tell(&self.stream, &l);
            self.mine.push_back((self.next, own));
            self.next += 1;
        }
        self.receive(frame);
        if self.end.is_some() {
            return None;
        }
        let Some(theirs) = self.theirs.remove(&frame) else {
            if self.closed {
                self.end = Some(Link::Left);
            }
            self.waiting.get_or_insert_with(Instant::now);
            return None;
        };
        self.waiting = None;
        let (at, mine) = self.mine.pop_front()?;
        debug_assert_eq!(at, frame);
        // Player 1's come first on both computers.
        let (mut all, second) = if self.player == 1 {
            (mine, theirs)
        } else {
            (theirs, mine)
        };
        all.extend(second);
        Some(all)
    }

    /// Call after each frame: compares state hashes now and then.
    pub fn stepped(&mut self, world: &World) {
        let frame = world.frame();
        if frame.is_multiple_of(HASH_EVERY) {
            let hash = world.state_hash();
            tell(&self.stream, &format!("hash {frame} {hash:016x}"));
            self.hashes.insert(frame, hash);
            self.compare();
        }
    }

    fn receive(&mut self, now: u64) {
        while !self.closed {
            match self.from.try_recv() {
                Ok(Msg::Actions(f, a)) => {
                    self.closed |= f != self.their_next || f > now + AHEAD;
                    self.their_next += 1;
                    self.theirs.insert(f, a);
                }
                Ok(Msg::Hash(f, h)) => {
                    self.their_hashes.insert(f, h);
                    self.closed |= self.their_hashes.len() > AHEAD as usize;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.closed = true,
            }
        }
        self.compare();
    }

    fn compare(&mut self) {
        while let Some((&f, &h)) = self.hashes.first_key_value() {
            let Some(theirs) = self.their_hashes.remove(&f) else {
                break;
            };
            self.hashes.remove(&f);
            if theirs != h {
                self.end = Some(Link::Drifted(f));
            }
        }
    }
}

impl Drop for Online {
    fn drop(&mut self) {
        // Says goodbye and lets the reader drain what's still coming for a
        // moment: closing over unread data would destroy our last actions.
        let shut = |how| {
            if let Ok(s) = self.stream.lock() {
                let _ = s.shutdown(how);
            }
        };
        shut(std::net::Shutdown::Write);
        let until = Instant::now() + Duration::from_millis(300);
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            if let Err(mpsc::RecvTimeoutError::Disconnected) = self.from.recv_timeout(left) {
                break;
            }
        }
        shut(std::net::Shutdown::Both);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::{Content, Game, registry};
    use std::path::PathBuf;
    use std::thread;

    const DUEL: &str = "noir-scene 1\nbind p1_up W\nbind p1_down S\nbind p2_up Up\nbind p2_down Down\nbind again Enter\n\
        [a]\nPosition x=10 y=90\nVelocity\nMove left= right= up=p1_up down=p1_down speed=60\n\
        [b]\nPosition x=90 y=90\nVelocity\nMove left= right= up=p2_up down=p2_down speed=60\n";

    fn scene(seed: u64, text: &str) -> (Content, World) {
        let s = noir_core::scene::load(text, &registry(), seed).unwrap();
        let content = Content::Scene {
            binds: s.binds,
            window: s.window,
            view: s.view,
            clear: s.clear,
            path: PathBuf::from("none/main.scene"),
            files: Vec::new(),
            rules: false,
            doubts: Vec::new(),
        };
        (content, s.world)
    }

    /// The two ends of a hosted game, each connected and ready to load.
    fn peers() -> (Peer, Peer) {
        let l = listen(0).unwrap();
        let at = SocketAddr::from(([127, 0, 0, 1], l.local_addr().unwrap().port()));
        let guest = thread::spawn(move || join(&[at]).unwrap());
        let host = host(&l, 7, |_| {}).unwrap();
        (host, guest.join().unwrap())
    }

    /// How a run ended, without its world, which can't change threads.
    struct Ended {
        hash: u64,
        frame: u64,
        checkpoints: Vec<(u64, u64)>,
        inputs: Vec<(u64, String)>,
        link: Option<Link>,
        /// Where the two paddles are.
        a: f32,
        b: f32,
    }

    /// Plays `frames` with `keys(frame)` as the keys going down or up.
    fn play(
        p: Peer,
        text: &'static str,
        frames: u64,
        keys: impl Fn(u64) -> Option<(&'static str, bool)>,
    ) -> Ended {
        let (content, world) = scene(p.seed, text);
        let online = p.start(&world, &content.actions()).unwrap();
        let mut g = Game::new(content, world, Some(frames), &[], 60, &[], false);
        g.play_online(online);
        while !g.done() && !matches!(g.link(), Some(Link::Left | Link::Drifted(_))) {
            let f = g.world.frame();
            if g.step() {
                if let Some((k, down)) = keys(f) {
                    g.button(k, down);
                }
            } else {
                thread::sleep(Duration::from_micros(200));
            }
        }
        let s = g.into_session();
        let y = |n| {
            let e = noir_core::scene::find(&s.world, n).unwrap();
            let p = s.world.get::<noir_core::components::Position>(e);
            p.unwrap().y
        };
        Ended {
            hash: s.world.state_hash(),
            frame: s.world.frame(),
            a: y("a"),
            b: y("b"),
            checkpoints: s.checkpoints,
            inputs: s.live_inputs,
            link: s.link,
        }
    }

    #[test]
    fn two_games_play_out_the_same() {
        let (h, g) = peers();
        assert_eq!((h.player, g.player, g.seed), (1, 2, 7));
        // Both players use W and S; each moves only their own.
        let guest = thread::spawn(move || {
            play(g, DUEL, 300, |f| match f {
                20 => Some(("S", true)),
                80 => Some(("S", false)),
                _ => None,
            })
        });
        let host = play(h, DUEL, 300, |f| match f {
            10 => Some(("W", true)),
            40 => Some(("W", false)),
            _ => None,
        });
        let guest = guest.join().unwrap();
        assert_eq!(host.hash, guest.hash);
        assert_eq!(host.checkpoints, guest.checkpoints);
        assert_eq!(host.inputs, guest.inputs);
        assert!((host.a - 60.0).abs() < 0.1, "{}", host.a);
        assert!((host.b - 150.0).abs() < 0.1, "{}", host.b);
        // What either side recorded replays alone.
        let (content, world) = scene(7, DUEL);
        let mut again = Game::new(
            content,
            world,
            Some(300),
            &host.inputs,
            60,
            &host.checkpoints,
            false,
        );
        while again.step() {}
        assert_eq!(again.world.state_hash(), host.hash);
    }

    #[test]
    fn a_player_who_leaves_ends_the_game_for_both() {
        let (h, g) = peers();
        let guest = thread::spawn(move || play(g, DUEL, 100, |_| None));
        let host = play(h, DUEL, 9999, |_| None);
        guest.join().unwrap();
        assert_eq!(host.link, Some(Link::Left));
        // Every action the guest sent before leaving was used.
        assert!(host.frame >= 100, "{}", host.frame);
    }

    #[test]
    fn different_games_are_refused_or_caught() {
        const OTHER: &str = "noir-scene 1\nbind p1_up W\nbind p2_up Up\n[a]\nPosition x=11 y=90\n";
        let (h, g) = peers();
        let t = thread::spawn(move || {
            let (c, w) = scene(g.seed, OTHER);
            g.start(&w, &c.actions()).err().unwrap()
        });
        let (c, w) = scene(h.seed, DUEL);
        assert!(
            h.start(&w, &c.actions())
                .err()
                .unwrap()
                .contains("different versions")
        );
        assert!(t.join().unwrap().contains("different versions"));
        assert!(
            for_two(&["p1_up".into(), "jump".into()])
                .unwrap_err()
                .contains("p2_")
        );

        // Game code that differs shows at the next comparison.
        let (h, g) = peers();
        let run = |p: Peer, cheat: bool| {
            let (c, w) = scene(p.seed, DUEL);
            let mut o = p.start(&w, &c.actions()).unwrap();
            let mut w = w;
            let s = c.schedule();
            while !matches!(o.link(), Link::Left | Link::Drifted(_)) {
                let Some(a) = o.exchange(w.frame(), &mut Vec::new(), &c.actions()) else {
                    thread::sleep(Duration::from_micros(200));
                    continue;
                };
                w.set_actions(a);
                s.run_frame(&mut w);
                if cheat && w.frame() == 70 {
                    w.spawn();
                }
                o.stepped(&w);
            }
            o.link()
        };
        let t = thread::spawn(move || run(g, true));
        assert_eq!(run(h, false), Link::Drifted(120));
        // The other end may see the hash or the closed connection first.
        assert!(matches!(t.join().unwrap(), Link::Drifted(120) | Link::Left));
    }

    #[test]
    fn strangers_get_nowhere() {
        let l = listen(0).unwrap();
        let at = SocketAddr::from(([127, 0, 0, 1], l.local_addr().unwrap().port()));
        let t = thread::spawn(move || {
            for text in ["GET / HTTP/1.1\r\n\r\n", "noir-online 999\n", "\n", ""] {
                let mut s = TcpStream::connect(at).unwrap();
                s.write_all(text.as_bytes()).unwrap();
            }
            let mut s = TcpStream::connect(at).unwrap();
            let _ = s.write_all(&vec![b'x'; MAX_LINE * 4]);
            join(&[at]).unwrap()
        });
        let mut dropped = 0;
        let h = host(&l, 1, |_| dropped += 1).unwrap();
        t.join().unwrap();
        assert_eq!((dropped, h.player), (5, 1));
    }

    /// Lines a hostile guest sends once the game runs, and what they do.
    #[test]
    fn hostile_lines_end_the_game() {
        let actions = scene(0, DUEL).0.actions();
        let ok = |l: &str| parse(l, 2, &actions).is_some();
        assert!(ok("in 5 p2_up again again:up p2_down:up") && ok("in 5") && ok("hash 60 ff"));
        for bad in [
            "",
            "in",
            "in x",
            "in 5 p1_up",
            "in 5 jump",
            "in 5 pointer:1,2",
            "in 5 p2_up:up:up",
            "in 5 stick:left:0,0",
            "in 5  p2_up",
            "in -1",
            "hash 60",
            "hash 60 xyz",
            "quit",
            "in 5 ../../secret",
        ] {
            assert!(!ok(bad), "{bad}");
        }
        assert!(!ok(&format!("in 5{}", " p2_up".repeat(MAX_ACTIONS + 1))));
        assert!(
            parse("in 5 pointer:1,2", 1, &actions).is_some(),
            "the host has the mouse"
        );

        for lines in [
            "in 99 p2_up\n",
            "in 2 p2_up\nin 2 p2_up\n",
            "in 2 p1_up\n",
            "junk\n",
        ] {
            let (h, mut g) = peers();
            let (c, w) = scene(h.seed, DUEL);
            let own = format!("ready {:016x}\n{lines}", fingerprint(&w, &c.actions()));
            g.stream.write_all(own.as_bytes()).unwrap();
            let mut o = h.start(&w, &c.actions()).unwrap();
            let mut f = 0;
            let start = Instant::now();
            while o.link() != Link::Left {
                assert!(start.elapsed() < Duration::from_secs(5), "{lines}");
                match o.exchange(f, &mut Vec::new(), &c.actions()) {
                    Some(a) => {
                        assert!(!a.iter().any(|a| a.starts_with("p1")));
                        f += 1;
                    }
                    None => thread::sleep(Duration::from_millis(1)),
                }
            }
            assert!(f <= 4, "{lines}: played on to {f}");
        }
    }

    #[test]
    fn a_slow_network_gets_a_longer_delay() {
        // A middleman that holds everything back 40 ms each way.
        let l = listen(0).unwrap();
        let host_at = SocketAddr::from(([127, 0, 0, 1], l.local_addr().unwrap().port()));
        let mid = TcpListener::bind("127.0.0.1:0").unwrap();
        let mid_at = mid.local_addr().unwrap();
        thread::spawn(move || {
            let (a, _) = mid.accept().unwrap();
            let b = TcpStream::connect(host_at).unwrap();
            for (from, to) in [(&a, &b), (&b, &a)] {
                let (mut from, mut to) = (from.try_clone().unwrap(), to.try_clone().unwrap());
                let _ = to.set_nodelay(true);
                let (tx, rx) = mpsc::channel::<(Instant, Vec<u8>)>();
                thread::spawn(move || {
                    let mut buf = [0; 4096];
                    while let Ok(n @ 1..) = std::io::Read::read(&mut from, &mut buf) {
                        let _ = tx.send((Instant::now(), buf[..n].to_vec()));
                    }
                });
                thread::spawn(move || {
                    for (t, data) in rx {
                        let due = t + Duration::from_millis(40);
                        thread::sleep(due.saturating_duration_since(Instant::now()));
                        let _ = to.write_all(&data);
                    }
                    let _ = to.shutdown(std::net::Shutdown::Write);
                });
            }
        });
        let guest = thread::spawn(move || {
            let p = join(&[mid_at]).unwrap();
            let delay = p.delay;
            (
                delay,
                play(p, DUEL, 90, |f| (f == 5).then_some(("Up", true))),
            )
        });
        let host = play(host(&l, 3, |_| {}).unwrap(), DUEL, 90, |_| None);
        let (delay, guest) = guest.join().unwrap();
        assert!(
            (4..=8).contains(&delay),
            "{delay} frames for 40 ms each way"
        );
        assert_eq!(host.hash, guest.hash);
        assert!(host.b < 30.0);
    }
}
