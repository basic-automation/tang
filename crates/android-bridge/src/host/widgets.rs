//! Host: no AppWidgetHost. Providers come from `widgets.txt` in the dev data
//! dir (WidgetHost.providers format) so the picker has rows; placed widgets
//! draw as Tang's empty frame (real widgets need the phone).

pub use crate::widget_providers::{parse_providers, Provider};

pub fn providers() -> Vec<Provider> {
    std::fs::read_to_string(crate::host::data_dir().join("widgets.txt")).map(|s| parse_providers(&s)).unwrap_or_default()
}
pub fn add(provider: &str, _serial: u64) -> Option<i32> {
    crate::host::record(format!("widget add {provider}"));
    let id = allocate()?;
    crate::events::send(crate::events::BridgeEvent::WidgetReady(id, true));
    Some(id)
}
pub fn place(_id: i32, _rect: [i32; 4], _dp: (i32, i32)) {}
pub fn retain(_ids: &[i32]) {}
pub fn preview(_provider: &str, _serial: u64, _w: u32, _h: u32) -> Option<crate::icons::IconRgba> {
    None
}
pub fn allocate() -> Option<i32> {
    static NEXT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(1000);
    Some(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}
/// Host: no AppWidgetHost, so nothing is bound (nothing to reconcile).
pub fn bound_ids() -> Option<Vec<i32>> {
    None
}
pub fn free(_id: i32) {}
pub fn remove(id: i32) {
    crate::host::record(format!("widget remove {id}"));
}
pub fn transform(_dx: f32, _alpha: f32) {}
pub fn set_visible(_v: bool) {}
