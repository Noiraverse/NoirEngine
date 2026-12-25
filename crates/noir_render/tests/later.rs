//! What shows up while a game runs looks as if it had been there from the start.

use std::path::Path;

use noir_core::World;
use noir_core::components::Image;
use noir_core::scene::{Registry, load};
use noir_render::{Offscreen, scene_frame, scene_frame_in, write_png};

/// A square, a triangle and other plain shapes instead of letters.
const FONT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/models/test.ttf");

fn scene(text: &str) -> World {
    let text = format!("noir-scene 1\n{text}");
    load(&text, &Registry::new(), 0).unwrap().world
}

fn screen() -> Option<Offscreen> {
    Offscreen::new(320, 180)
        .inspect_err(|e| eprintln!("no pictures: {e}"))
        .ok()
}

fn text(size: f32) -> World {
    scene(&format!(
        "[t]\nPosition x=160 y=90\nText text=\"AB\" size={size} font=\"{FONT}\"\n"
    ))
}

#[test]
fn growing_letters_look_like_exact_ones() {
    let (Some(mut game), Some(mut still)) = (screen(), screen()) else {
        return;
    };
    game.renderer.hurry();
    let mut lit = 0;
    for step in 0..120 {
        let world = text(1.0 + step as f32 * 0.13);
        let frame = scene_frame(&world, [320.0, 180.0], [0, 0, 0, 255]);
        let (a, b) = (game.render(&frame).unwrap(), still.render(&frame).unwrap());
        // Edges may be softer, and nothing may move or be missing.
        let far = a.iter().zip(&b).filter(|(a, b)| a.abs_diff(**b) > 128);
        let shown = b.iter().filter(|v| **v > 128).count();
        lit = lit.max(shown);
        assert!(far.count() < 60 + shown / 50, "step {step}");
    }
    assert!(lit > 4000);
    // Once it stays as it is, it is the exact one.
    let frame = scene_frame(&text(9.3), [320.0, 180.0], [0, 0, 0, 255]);
    for _ in 0..40 {
        game.draw(&frame).unwrap();
    }
    assert!(game.render(&frame).unwrap() == still.render(&frame).unwrap());
}

#[test]
fn images_that_come_later_look_the_same() {
    let (Some(mut game), dir) = (screen(), std::env::temp_dir()) else {
        return;
    };
    let dir = dir.join(format!("noir-later-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut text = String::new();
    for i in 0..24u32 {
        // Larger and larger, so that the texture for all of them has to grow.
        let side = 8 + i * 12;
        let color = [i as u8 * 10, 255 - i as u8 * 10, (i % 5) as u8 * 50, 255];
        let half = |at: u32| {
            if at % side < side / 2 {
                color
            } else {
                [9, 9, 9, 255]
            }
        };
        let px: Vec<u8> = (0..side * side).flat_map(half).collect();
        write_png(&dir.join(format!("{i}.png")), side, side, &px).unwrap();
        let (x, y) = (i % 8 * 40 + 20, i / 8 * 50 + 30);
        text += &format!("[s{i}]\nPosition x={x} y={y}\nSprite w=30 h=30\nImage file={i}.png\n");
    }
    let draw = |world: &World, dir: &Path| scene_frame_in(world, [320.0, 180.0], [0; 4], dir);
    let all = scene(&text);
    let mut world = scene(&text);
    for e in world.entities_with::<Image>() {
        world.get_mut::<Image>(e).unwrap().file.clear();
    }
    for (e, image) in all.query::<Image>() {
        *world.get_mut::<Image>(e).unwrap() = image.clone();
        game.draw(&draw(&world, &dir)).unwrap();
    }
    let later = game.render(&draw(&world, &dir)).unwrap();
    assert_eq!(game.renderer.sprite_batches(), 1);
    let fresh = screen().unwrap().render(&draw(&all, &dir)).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(later == fresh);
}
