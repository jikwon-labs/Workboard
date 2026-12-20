// An audit of what an AI tool (src/control.rs) is told about each screen,
// for manual QA: it opens every screen of the layout audit (`all_screens`)
// in English at 1440x900, reads it as get_screen does and lists what a
// person sees and could use but nobody could name:
// - unnamed control: it takes a click, has no accessibility name and no
//   words painted on it (an icon); listed with the named things nearest
//   to it, to find it in the code
// - unnamed field: a text field with no name, holding text (an empty one
//   is called by its grey words)
// It reports instead of failing. Run it by hand:
// WB_AX_OUT=/tmp/ax cargo test --release --bin workboard ax_audit -- --ignored --nocapture
// WB_AX_ONLY=chat,settings (substrings of screen names)
// It writes screens.txt (every screen), opened.tsv (the ones it opened,
// with how many things get_screen listed) and hits.tsv (screen, kind,
// size and neighbours, where).

use super::layout_audit::{all_screens, audit_window};
use super::*;
use serde_json::json;

/// What on the screen showing has no name: (kind, what, where), and how
/// many things get_screen listed.
fn check(h: &mut Ui1) -> (Vec<(&'static str, String, Rect)>, usize) {
    let screen = h.call("get_screen", json!({})).unwrap();
    let listed = screen["controls"].as_array().map_or(0, |c| c.len());
    let mut out = vec![];
    for g in h.app.control_gaps(&h.ctx) {
        let at = g.rect.center();
        let mut near: Vec<(f32, &str)> =
            h.ax.iter()
                .filter(|n| !n.label.is_empty() && n.rect != g.rect)
                .map(|n| (n.rect.center().distance(at), n.label.as_str()))
                .filter(|(d, _)| *d < 260.0)
                .collect();
        near.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        near.dedup_by(|a, b| a.1 == b.1);
        let near: Vec<&str> = near.iter().take(3).map(|(_, n)| *n).collect();
        out.push((
            if g.field {
                "unnamed field"
            } else {
                "unnamed control"
            },
            format!(
                "{:.0}x{:.0} near {}",
                g.rect.width(),
                g.rect.height(),
                near.join(" | ")
            ),
            g.rect,
        ));
    }
    (out, listed)
}

#[test]
#[ignore = "manual QA report"]
fn ax_audit() {
    let out_dir = std::env::var("WB_AX_OUT")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::env::temp_dir().join("workboard-ax-audit"));
    let only: Vec<String> = std::env::var("WB_AX_ONLY")
        .unwrap_or_default()
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let names: Vec<String> = {
        let h = audit_window(1440.0, 900.0);
        all_screens(&h).into_iter().map(|(n, _)| n).collect()
    };
    let _ = std::fs::create_dir_all(&out_dir);
    let _ = std::fs::write(out_dir.join("screens.txt"), names.join("\n"));
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut lines: Vec<String> = vec![];
    let mut opened: Vec<String> = vec![];
    for (i, name) in names.iter().enumerate() {
        if !only.is_empty() && !only.iter().any(|o| name.contains(o.as_str())) {
            continue;
        }
        // a screen that only a narrow window has is opened in one
        let open = |w: f32| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut h = audit_window(w, 900.0);
                let go = all_screens(&h).into_iter().nth(i).unwrap().1;
                go(&mut h);
                h.settle();
                h.settle();
                check(&mut h)
            }))
        };
        let r = open(1440.0).or_else(|_| open(700.0));
        match r {
            Ok((hits, listed)) => {
                opened.push(format!("{}\t{}\t{}\t{}", i, name, listed, hits.len()));
                for (kind, what, r) in hits {
                    lines.push(format!(
                        "{}\t{}\t{}\t{}\t{:.0},{:.0},{:.0},{:.0}",
                        i,
                        name,
                        kind,
                        what.replace(['\n', '\t'], " "),
                        r.min.x,
                        r.min.y,
                        r.max.x,
                        r.max.y
                    ));
                }
            }
            Err(_) => opened.push(format!("{}\t{}\tcould not open", i, name)),
        }
    }
    std::panic::set_hook(quiet);
    let _ = std::fs::write(out_dir.join("opened.tsv"), opened.join("\n"));
    let _ = std::fs::write(out_dir.join("hits.tsv"), lines.join("\n"));
    println!(
        "{} of {} screens opened, {} hits, written to {}",
        opened.len(),
        names.len(),
        lines.len(),
        out_dir.display()
    );
}
