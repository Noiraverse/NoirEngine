use std::cell::RefCell;
use std::rc::Rc;

use noir_core::replay::{self, Replay};
use noir_core::sample::{self, Position};
use noir_core::{Component, Schedule, World};

fn inputs(list: &[(u64, &str)]) -> Vec<(u64, String)> {
    list.iter().map(|(f, a)| (*f, a.to_string())).collect()
}

/// Records a sample run with inputs, as `noir run --record` does.
fn record(seed: u64, frames: u64, ins: &[(u64, &str)]) -> Replay {
    let ins = inputs(ins);
    let mut w = sample::world(seed);
    let cps = replay::run(&mut w, &sample::schedule(), frames, &ins, 60, &[]).unwrap();
    Replay {
        seed,
        frames,
        checkpoint_every: 60,
        inputs: ins,
        steps: Vec::new(),
        checkpoints: cps,
        saved: vec!["best Best score=3".into()],
        goals: vec!["best.score >= 3".into()],
    }
}

fn play(r: &Replay) -> Result<Vec<(u64, u64)>, replay::Divergence> {
    let mut w = sample::world(r.seed);
    replay::run(
        &mut w,
        &sample::schedule(),
        r.frames,
        &r.inputs,
        r.checkpoint_every,
        &r.checkpoints,
    )
}

#[test]
fn record_then_replay_gives_identical_hashes() {
    let rec = record(
        42,
        600,
        &[(10, "spawn"), (100, "reverse"), (250, "despawn")],
    );
    assert_eq!(rec.checkpoints.len(), 10);
    let text = rec.to_text();
    let parsed = Replay::parse(&text).unwrap();
    assert_eq!(parsed, rec, "text round trip is lossless");
    assert_eq!(play(&parsed).unwrap(), rec.checkpoints);
}

#[test]
fn inputs_change_the_outcome() {
    let plain = record(42, 300, &[]);
    let reversed = record(42, 300, &[(100, "reverse")]);
    assert_eq!(
        plain.checkpoints[0], reversed.checkpoints[0],
        "same before frame 100"
    );
    assert_ne!(plain.checkpoints.last(), reversed.checkpoints.last());
}

#[test]
fn tampered_replay_fails_at_first_checkpoint_after_the_change() {
    let mut rec = record(7, 600, &[(100, "reverse"), (400, "spawn")]);
    rec.inputs[0].0 = 130; // move the reverse from frame 100 to 130
    let d = play(&rec).unwrap_err();
    assert_eq!(
        d.frame, 120,
        "first checkpoint after the original frame 100"
    );
    assert_eq!(d.last_good_frame, 60);
    assert_ne!(d.expected, d.actual);
}

#[test]
fn tampered_checkpoint_hash_is_reported() {
    let mut rec = record(7, 300, &[]);
    rec.checkpoints[2].1 ^= 1;
    let d = play(&rec).unwrap_err();
    assert_eq!((d.frame, d.last_good_frame), (180, 120));
}

#[test]
fn spawn_and_despawn_actions_change_entity_count() {
    let mut w = sample::world(1);
    let s = sample::schedule();
    let ins = inputs(&[(0, "spawn"), (0, "spawn"), (1, "despawn")]);
    replay::run(&mut w, &s, 2, &ins, 60, &[]).unwrap();
    assert_eq!(w.len(), sample::ENTITY_COUNT + 1);
    assert!(
        w.query::<Position>().iter().all(|(e, _)| e.index() != 0),
        "despawn removes the lowest index"
    );
}

#[derive(Debug)]
struct Tag(u32);
impl Component for Tag {
    const NAME: &'static str = "Tag";
}

#[test]
fn deferred_changes_apply_in_queue_order_after_each_system() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut w = World::new(0);
    for i in 0..3 {
        let l = log.clone();
        w.defer(move |w| {
            l.borrow_mut().push(i);
            let e = w.spawn();
            w.insert(e, Tag(i));
            if i == 0 {
                let l = l.clone();
                w.defer(move |_| l.borrow_mut().push(99)); // queued while applying
            }
        });
    }
    assert!(w.is_empty(), "nothing happens until the sync point");
    w.apply_deferred();
    assert_eq!(*log.borrow(), [0, 1, 2, 99]);
    let tags: Vec<u32> = w.query::<Tag>().iter().map(|(_, t)| t.0).collect();
    assert_eq!(tags, [0, 1, 2], "entity indices follow queue order");

    // In a schedule, the second system sees what the first one queued.
    let mut s = Schedule::new();
    s.add_system("queue", |w: &mut World| {
        let e = w.entities()[0];
        w.defer_despawn(e);
        assert_eq!(w.len(), 3, "despawn is deferred");
    })
    .add_system("check", |w: &mut World| assert_eq!(w.len(), 2));
    s.run_frame(&mut w);
}

#[test]
fn parse_errors_name_the_line() {
    let err = |t: &str| Replay::parse(t).unwrap_err();
    assert!(err("").contains("empty"));
    assert!(err("hello").contains("line 1"));
    assert!(err("noir-replay 1\nseed 1\nframes x").contains("line 3"));
    assert!(err("noir-replay 1\nseed 1\nframes 10\nbogus 1").contains("unknown key `bogus`"));
    assert!(err("noir-replay 1\nseed 1\nframes 10\ninput 10 spawn").contains("only 10 frames"));
    assert!(err("noir-replay 1\nframes 10").contains("missing `seed"));
    assert!(err("noir-replay 1\nseed 1\nframes 9\ncheckpoint_every 0").contains("at least 1"));
    assert!(err("noir-replay 1\nseed 1\nframes 9\ncheckpoint 3 zz").contains("hexadecimal"));

    let ok = Replay::parse("# comment\nnoir-replay 1\n\nseed 5\nframes 9\ninput 4 b\ninput 2 a\n")
        .unwrap();
    assert_eq!(ok.checkpoint_every, replay::DEFAULT_CHECKPOINT_EVERY);
    assert_eq!(ok.inputs, inputs(&[(2, "a"), (4, "b")]), "sorted by frame");
}

#[test]
fn live_actions_match_the_same_inputs_recorded() {
    // The windowed player feeds key presses as live actions; a recording of
    // them must replay to the same state.
    let s = sample::schedule();
    let mut live = sample::world(42);
    let mut runner = replay::Runner::new(&[], 60, &[]);
    for f in 0..180 {
        let keys = if f == 50 {
            vec!["reverse".to_string(), "spawn".to_string()]
        } else {
            vec![]
        };
        runner.step(&mut live, &s, keys).unwrap();
    }
    let recorded = vec![(50, "reverse".to_string()), (50, "spawn".to_string())];
    let mut replayed = sample::world(42);
    let cps = replay::run(&mut replayed, &s, 180, &recorded, 60, &runner.taken).unwrap();
    assert_eq!(cps, runner.taken);
    assert_eq!(live.state_hash(), replayed.state_hash());
}

#[test]
fn checkpoints_off_the_grid_are_refused() {
    // CODE-5: these used to be skipped, so bogus hashes passed.
    let base = "noir-replay 1\nseed 0\nframes 120\ncheckpoint_every 60\n";
    for bad in [
        "checkpoint 0 0000000000000000",
        "checkpoint 61 0000000000000000",
    ] {
        let err = Replay::parse(&format!("{base}{bad}\n")).unwrap_err();
        assert!(err.contains("not on the checkpoint grid"), "{err}");
    }
    assert!(Replay::parse(&format!("{base}checkpoint 120 0000000000000000\n")).is_ok());
}

#[test]
fn huge_frame_counts_are_refused() {
    // SEC-5: a replay with no limit on its length could keep a run going for years.
    let err =
        Replay::parse("noir-replay 1\nseed 0\nframes 18446744073709551615\ncheckpoint_every 60\n")
            .unwrap_err();
    assert!(err.contains("at most"), "{err}");
    let most = format!(
        "noir-replay 1\nseed 0\nframes {}\ncheckpoint_every 60\n",
        replay::MAX_FRAMES
    );
    assert!(Replay::parse(&most).is_ok());
}

#[test]
fn every_checkpoint_a_replay_may_name_is_checked() {
    // A checkpoint that loads but is never compared would let a changed game pass.
    for every in 1..=7 {
        for frames in 0..=20 {
            for at in 0..=22 {
                let text = format!(
                    "noir-replay 1\nseed 1\nframes {frames}\ncheckpoint_every {every}\ncheckpoint {at} 0\n"
                );
                let Ok(r) = Replay::parse(&text) else {
                    continue;
                };
                // No state hashes to 0, so the run must stop at that frame.
                let d = play(&r).expect_err("the checkpoint was skipped");
                assert_eq!(d.frame, at, "frames {frames}, every {every}");
            }
        }
    }
}

#[test]
fn a_script_can_click_and_wait() {
    let base = "noir-replay 1\nseed 0\nframes 60\n";
    let r = Replay::parse(&format!(
        "{base}input 9 a\nclick 3 play\nwait banner.text == \"YOU WON\"\ninput 100 b\n"
    ))
    .unwrap();
    assert_eq!(r.inputs, []);
    use noir_core::replay::Step::{Click, Input, Wait};
    let steps = [
        Input(9, "a".into()),
        Click(3, "play".into()),
        Wait("banner.text == \"YOU WON\"".into()),
        Input(100, "b".into()),
    ];
    assert_eq!(r.steps, steps);
    for (line, says) in [
        ("wait", "line 4: `wait` needs something to wait for"),
        ("click play", "line 4: expected `click FRAME BUTTON`"),
        ("click x play", "line 4: a frame number must be"),
    ] {
        let err = Replay::parse(&format!("{base}{line}\n")).unwrap_err();
        assert!(err.contains(says), "{err}");
    }
}
