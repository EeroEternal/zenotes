mod api;
mod models;
mod omarchy_theme;
mod storage;
mod ui;

use gpui::{
    AppContext as _, Bounds, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};
use gpui_component::Root;
use gpui_kit_assets::AllAssets;

use crate::omarchy_theme::OmarchyPalette;
use crate::ui::{ZeNotesApp, register_keybindings};

fn main() {
    let app = gpui_platform::application()
        .with_assets(AllAssets)
        .with_quit_mode(gpui::QuitMode::LastWindowClosed);

    app.run(move |cx| {
        gpui_component::init(cx);
        OmarchyPalette::load_from_system().apply_to_gpui_theme(cx);
        register_keybindings(cx);

        let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("ZeNotes".into()),
                ..Default::default()
            }),
            app_id: Some("zenotes".to_string()),
            window_min_size: Some(size(px(840.), px(560.))),
            focus: true,
            show: true,
            ..Default::default()
        };

        let opening = cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| ZeNotesApp::new(window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        });

        cx.spawn(async move |cx| {
            if let Err(err) = opening.await {
                eprintln!("zenotes: failed to open window: {err:#}");
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
    });
}
