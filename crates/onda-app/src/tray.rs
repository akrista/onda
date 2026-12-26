use anyhow::{Context, Result};
use image::ImageReader;
use std::io::Cursor;

const TRAY_TOOLTIP: &str = "onda — LAN audio routing";
const MENU_OPEN: &str = "Show onda";
const MENU_QUIT: &str = "Quit onda";

pub struct TrayActions {
    pub on_show: Box<dyn Fn() + Send + Sync + 'static>,
    pub on_quit: Box<dyn Fn() + Send + Sync + 'static>,
}

fn decode_icon_rgba() -> Result<(Vec<u8>, u32, u32)> {
    let png = include_bytes!("../../../assets/onda.png");
    let image = ImageReader::new(Cursor::new(png))
        .with_guessed_format()
        .context("failed to read tray icon image")?
        .decode()
        .context("failed to decode tray icon image")?;
    let resized = image.resize_exact(32, 32, image::imageops::FilterType::Lanczos3);
    Ok((
        resized.to_rgba8().into_raw(),
        resized.width(),
        resized.height(),
    ))
}

fn dispatch(action: &Box<dyn Fn() + Send + Sync + 'static>) {
    let action = unsafe { ptr_copy(action) };
    let _ = slint::invoke_from_event_loop(move || action());
}

// The closure lives as long as the tray service/handler; the pointer stays valid
// for the process lifetime because the trays are never torn down.
unsafe fn ptr_copy(action: &Box<dyn Fn() + Send + Sync + 'static>) -> Box<dyn Fn() + Send + Sync + 'static> {
    unsafe { std::mem::transmute_copy(action) }
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use ksni::menu::StandardItem;

    struct Tray {
        actions: TrayActions,
        rgba: Vec<u8>,
    }

    impl ksni::Tray for Tray {
        fn id(&self) -> String {
            env!("CARGO_PKG_NAME").to_string()
        }

        fn title(&self) -> String {
            TRAY_TOOLTIP.to_string()
        }

        fn icon_pixmap(&self) -> Vec<ksni::Icon> {
            // ksni expects ARGB32 in network byte order; decode_icon_rgba gives RGBA.
            let mut argb = self.rgba.clone();
            for pixel in argb.chunks_exact_mut(4) {
                pixel.rotate_right(1);
            }
            vec![ksni::Icon {
                width: 32,
                height: 32,
                data: argb,
            }]
        }

        fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
            let show = StandardItem {
                label: MENU_OPEN.into(),
                activate: Box::new(|tray: &mut Self| dispatch(&tray.actions.on_show)),
                ..Default::default()
            };
            let quit = StandardItem {
                label: MENU_QUIT.into(),
                activate: Box::new(|tray: &mut Self| dispatch(&tray.actions.on_quit)),
                ..Default::default()
            };
            vec![show.into(), ksni::MenuItem::Separator, quit.into()]
        }
    }

    pub fn start(actions: TrayActions) -> Result<()> {
        let (rgba, _, _) = decode_icon_rgba()?;
        let tray = Tray { actions, rgba };
        use ksni::blocking::TrayMethods;
        tray.spawn().context("failed to create system tray icon")?;
        Ok(())
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use super::*;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::TrayIconBuilder;

    pub fn start(actions: TrayActions) -> Result<()> {
        let (rgba, width, height) = decode_icon_rgba()?;
        let icon =
            tray_icon::Icon::from_rgba(rgba, width, height).context("invalid tray icon data")?;

        let menu = Menu::new();
        let show = MenuItem::new(MENU_OPEN, true, None);
        let quit = MenuItem::new(MENU_QUIT, true, None);
        menu.append_items(&[&show, &quit])?;

        let quit_id = quit.id().clone();
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(TRAY_TOOLTIP)
            .with_icon(icon)
            .build()
            .context("failed to create system tray icon")?;
        // Dropping the TrayIcon removes the tray icon, so keep it alive for the
        // whole process lifetime.
        std::mem::forget(tray);

        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id() == &quit_id {
                dispatch(&actions.on_quit);
            } else {
                dispatch(&actions.on_show);
            }
        }));
        Ok(())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "windows")))]
mod imp {
    use super::*;

    pub fn start(_actions: TrayActions) -> Result<()> {
        Ok(())
    }
}

pub fn start(on_show: impl Fn() + Send + Sync + 'static, on_quit: impl Fn() + Send + Sync + 'static) -> Result<()> {
    imp::start(TrayActions {
        on_show: Box::new(on_show),
        on_quit: Box::new(on_quit),
    })
}
