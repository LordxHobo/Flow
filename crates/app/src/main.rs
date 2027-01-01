#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod aim;
mod app;
mod assets;
mod field;
mod files;
mod media;
mod platform;
mod preview;
mod show;
mod theme;
mod view;
mod watch;
mod work;

use gpui::*;
use std::path::PathBuf;

fn main() {
    let file = platform::settings_file();
    let settings = flow_core::settings::load(&file);
    let open = std::env::args_os().nth(1).map(PathBuf::from).filter(|p| p.is_dir());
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
        let window = cx.open_window(options, |window, cx| cx.new(|cx| app::Flow::new(settings, file, open, window, cx)));
        cx.spawn(async move |cx| {
            window.await.expect("a window");
            cx.update(|cx| cx.activate(true));
        })
        .detach();
    });
}
