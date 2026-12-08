//! `statsbar-panel [--page cpu|memory|battery|network|gpu|bluetooth]`. The daemon's menus pass
//! the page; without one the window opens on CPU.

use std::ffi::OsString;

use statsbar_core::ipc::Page;

/// The arguments after the program name.
pub fn page_from_args(args: &[OsString]) -> Result<Page, String> {
    match args {
        [] => Ok(Page::Cpu),
        [flag, page] if flag == "--page" => match page.to_str() {
            Some("cpu") => Ok(Page::Cpu),
            Some("memory") => Ok(Page::Memory),
            Some("battery") => Ok(Page::Battery),
            Some("network") => Ok(Page::Network),
            Some("gpu") => Ok(Page::Gpu),
            Some("bluetooth") => Ok(Page::Bluetooth),
            _ => Err(format!(
                "unknown page {page:?}; expected cpu|memory|battery|network|gpu|bluetooth"
            )),
        },
        _ => Err(
            "usage: statsbar-panel [--page cpu|memory|battery|network|gpu|bluetooth]".to_owned(),
        ),
    }
}
