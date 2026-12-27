use crate::{Game, view};
use bs_cordl::UnityEngine::{Color, Object, Vector2};
use quest_hook::libil2cpp::Il2CppString;
use std::time::Instant;
use tracing::info;

/// Runs `f` six times. The first is logged by itself, because it includes looking the methods up.
fn time(what: &str, mut f: impl FnMut() -> Game) -> Game {
    let mut ms = Vec::new();
    for _ in 0..6 {
        let start = Instant::now();
        f()?;
        ms.push(start.elapsed().as_secs_f64() * 1e3);
    }
    let first = ms.remove(0);
    ms.sort_by(f64::total_cmp);
    info!(
        "measure: {what}: first {first:.3} ms, median {:.3} ms",
        ms[2]
    );
    Ok(())
}

pub fn run() -> Game {
    view::open()?;
    let view = view::current().expect("just opened");
    let (mut image, mut label) = (view.image.as_gc(), view.label.as_gc());
    let mut rect = image.get_rectTransform()?;
    time("1,000 position writes", || {
        for i in 0..1000 {
            rect.set_anchoredPosition(Vector2 {
                x: (i % 7) as f32 * 0.1,
                y: 0.0,
            })?;
        }
        Ok(())
    })?;
    time("1,000 color writes", || {
        for i in 0..1000 {
            image.set_color(Color {
                r: (i % 7) as f32 * 0.1,
                g: 0.5,
                b: 1.0,
                a: 1.0,
            })?;
        }
        Ok(())
    })?;
    time("1,000 text measurements", || {
        for i in 0..1000 {
            let text = Il2CppString::new(format!("Song number {i}"));
            label.GetPreferredValues_Il2CppString_f32_f32_3(text, 60.0, 0.0)?;
        }
        Ok(())
    })?;
    let parent = view.screen.as_gc().get_transform()?;
    time("100 new labels", || {
        for i in 0..100 {
            let mut label = view::label(parent, &format!("Label {i}"))?;
            Object::Destroy_Object1(label.get_gameObject()?.cast().unwrap())?;
        }
        Ok(())
    })
}
