use crate::{Game, guard, installed, view};
use bs_cordl::UnityEngine::{SceneManagement::SceneManager, Time};
use quest_hook::hook;
use std::{
    cell::Cell,
    time::{Duration, Instant},
};
use tracing::info;

#[derive(Clone, Copy, Default)]
struct Count {
    last_frame: i32,
    calls: u32,
    skipped: i32,
    repeated: u32,
    next_log: f32,
    ours: Duration,
}
thread_local! {
    static COUNT: Cell<Count> = Cell::default();
}

pub fn install() {
    installed("SendPreWillRenderCanvases", canvas_frame.install());
}

#[hook("UnityEngine", "Canvas", "SendPreWillRenderCanvases")]
fn canvas_frame() {
    let start = Instant::now();
    guard("frame", step);
    COUNT.set(Count {
        ours: COUNT.get().ours + start.elapsed(),
        ..COUNT.get()
    });
    canvas_frame.original()
}

fn step() -> Game {
    let (frame, now) = (Time::get_frameCount()?, Time::get_unscaledTime()?);
    let mut c = COUNT.get();
    c.calls += 1;
    if c.last_frame == frame {
        c.repeated += 1
    } else if c.last_frame > 0 {
        c.skipped += frame - c.last_frame - 1
    }
    c.last_frame = frame;
    if now >= c.next_log {
        let scene = SceneManager::GetActiveScene()
            .and_then(|mut scene| scene.get_name())
            .map(|name| name.to_string_lossy())
            .unwrap_or_else(|_| "<unknown>".into());
        let us = c.ours.as_secs_f64() * 1e6 / c.calls as f64;
        info!(
            "frames scene={scene} calls={} skipped={} repeated={} us={us:.1}",
            c.calls, c.skipped, c.repeated
        );
        c = Count {
            last_frame: frame,
            next_log: now + 5.0,
            ..Count::default()
        };
    }
    COUNT.set(c);
    view::tick(now)
}
