fn main() {
    disable_dmabuf_on_x11();
    app_config_manager::run();
}

/// WebKitGTK's DMA-BUF renderer fails on some X11 setups ("Failed to create GBM
/// buffer"), and the window then stays empty while the app itself runs. Wayland
/// sessions are unaffected, so the fallback is limited to X11 and can be
/// overridden by setting the variable explicitly.
fn disable_dmabuf_on_x11() {
    let forced = std::env::var("GDK_BACKEND").is_ok_and(|value| value.contains("x11"));
    let x11 = forced
        || (std::env::var_os("WAYLAND_DISPLAY").is_none() && std::env::var_os("DISPLAY").is_some());
    if x11 && std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        // SAFETY: called before any thread is started.
        unsafe { std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1") };
    }
}
