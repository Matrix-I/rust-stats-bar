use std::ffi::OsString;

use statsbar_core::ipc::Page;
use statsbar_panel::cli::page_from_args;

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

#[test]
fn the_page_comes_from_the_flag_and_defaults_to_cpu() {
    assert_eq!(page_from_args(&args(&[])), Ok(Page::Cpu));
    assert_eq!(page_from_args(&args(&["--page", "cpu"])), Ok(Page::Cpu));
    assert_eq!(
        page_from_args(&args(&["--page", "memory"])),
        Ok(Page::Memory)
    );
    assert_eq!(
        page_from_args(&args(&["--page", "battery"])),
        Ok(Page::Battery)
    );
    assert_eq!(
        page_from_args(&args(&["--page", "network"])),
        Ok(Page::Network)
    );
    assert_eq!(page_from_args(&args(&["--page", "gpu"])), Ok(Page::Gpu));
    assert_eq!(
        page_from_args(&args(&["--page", "bluetooth"])),
        Ok(Page::Bluetooth)
    );
}

#[test]
fn anything_else_is_a_usage_error() {
    for bad in [
        &["--page"][..],
        &["--page", "unknown"],
        &["memory"],
        &["--page", "cpu", "x"],
    ] {
        let err = page_from_args(&args(bad)).unwrap_err();
        assert!(
            err.contains("cpu|memory|battery|network|gpu|bluetooth"),
            "{bad:?} gave {err:?}"
        );
    }
}
