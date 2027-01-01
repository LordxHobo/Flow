#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod aim;
mod app;
mod assets;
mod field;
mod files;
mod media;
mod one;
mod platform;
mod preview;
mod settings;
mod show;
mod theme;
mod update;
mod view;
mod watch;
mod work;

use flow_core::news;
use gpui::*;

/// Also what the page of each release says.
pub const NEWS: &str = include_str!("../../../CHANGELOG.md");

fn main() {
    let word = std::env::args_os().nth(1).unwrap_or_default();
    if word == update::TRY {
        // Getting this far is all that it is about.
        return;
    }
    let open = Some(one::asked(&word)).filter(|p| p.is_dir());
    if open.as_ref().is_some_and(|p| one::hand_over(p)) {
        return;
    }
    if let Some(exe) = update::exe() {
        one::settle(exe);
    }
    let file = platform::settings_file();
    let known = file.exists();
    let mut settings = flow_core::settings::load(&file);
    let all = news::parse(NEWS);
    let fresh = if known { news::since(&all, settings.seen.as_deref()) } else { Vec::new() };
    settings.seen = Some(env!("CARGO_PKG_VERSION").into());
    let again = word == update::TOOK_OVER;
    gpui_platform::application().with_assets(assets::Assets).run(move |cx: &mut App| {
        cx.text_system().add_fonts(assets::fonts()).expect("the built-in font");
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let usual = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        // A screen may have been unplugged since: a window nobody can reach is of no use.
        let last = settings.window.map(|p| (Bounds::new(point(px(p.x), px(p.y)), size(px(p.w), px(p.h))), p.maximized)).filter(|(b, _)| {
            let top = Bounds::new(b.origin + point(b.size.width / 2., px(20.)), size(px(1.), px(1.)));
            cx.displays().iter().any(|d| d.bounds().intersects(&top))
        });
        let window_bounds = Some(match last {
            Some((b, true)) => WindowBounds::Maximized(b),
            Some((b, false)) => WindowBounds::Windowed(b),
            None => WindowBounds::Windowed(usual),
        });
        let options = WindowOptions {
            window_bounds,
            titlebar: Some(TitlebarOptions { title: Some("Flow".into()), appears_transparent: true, traffic_light_position: None }),
            window_background: WindowBackgroundAppearance::Opaque,
            window_min_size: Some(size(px(620.), px(420.))),
            app_id: Some("Flow".into()),
            ..Default::default()
        };
        let window = cx.open_window(options, move |window, cx| {
            cx.new(|cx| app::Flow::new(settings, file, app::Start { open, again, fresh }, window, cx))
        });
        cx.spawn(async move |cx| {
            let window = window.await.expect("a window");
            cx.update(|cx| cx.activate(true));
            let (tell, folders) = async_channel::unbounded();
            one::listen(tell);
            if again {
                // The old one is closing just now, and Windows then puts something else in front.
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let _ = window.update(cx, |_, window, _| window.activate_window());
            }
            while let Ok(folder) = folders.recv().await {
                let shown = window.update(cx, |flow: &mut app::Flow, window, cx| {
                    flow.open_from_outside(folder, cx);
                    window.activate_window();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    });
}
