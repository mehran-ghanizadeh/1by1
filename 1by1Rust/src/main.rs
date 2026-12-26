//! 1by1 Player — Rust + GPUI rewrite (MVP).
#![cfg_attr(all(target_os = "windows", not(test)), windows_subsystem = "windows")]

mod audio;
mod platform;
mod source;
mod state;
mod ui;

use audio::{AudioEngine, NullEngine, RodioEngine};
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use gpui_platform::application;
use source::LocalFolderSource;
use state::settings;
use state::PlayerState;
use ui::PlayerView;

fn main() {
    let settings_path = settings::settings_path();
    let settings = settings::Settings::load_from(&settings_path);

    let engine: Box<dyn AudioEngine> = match RodioEngine::new() {
        Ok(e) => Box::new(e),
        Err(e) => {
            eprintln!("audio output unavailable: {e}");
            Box::new(NullEngine)
        }
    };
    let mut state = PlayerState::new(Box::new(LocalFolderSource::new()), engine, settings, settings_path);
    let launch_target = state::player::parse_launch_args(std::env::args_os().skip(1));
    state.apply_launch_target(launch_target);

    application().with_assets(ui::assets::EmbeddedAssets).run(move |cx: &mut App| {
        if let Err(e) = cx.text_system().add_fonts(ui::fonts::font_data()) {
            eprintln!("could not register bundled fonts: {e}");
        }
        let bounds = Bounds::centered(None, size(px(430.), px(580.)), cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(340.), px(320.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("1by1 Player".into()),
                    appears_transparent: true,
                    ..Default::default()
                }),
                app_id: Some("1by1".into()),
                ..Default::default()
            },
            |_, cx| cx.new(|cx| PlayerView::new(state, cx)),
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
