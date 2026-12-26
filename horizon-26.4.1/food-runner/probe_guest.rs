#![no_std]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { core::arch::wasm32::unreachable() }

#[link(wasm_import_module = "nclr_api")]
unsafe extern "C" {
    #[link_name = "ext_cap@1.0"]
    fn cap(base: f64, limit: f64, a: f64, b: f64, c: f64) -> f64;
}
#[link(wasm_import_module = "nclr_text")]
unsafe extern "C" {
    #[link_name = "ext_upper@1.0"]
    fn upper(src: *const u8, len: i32, dst: *mut u8, capacity: i32) -> i32;
}

#[unsafe(no_mangle)]
pub extern "C" fn probe() -> i32 {
    let mut out = [0u8; 3];
    let value = unsafe { cap(8., 3., 0., 0., 0.) };
    let len = unsafe { upper(b"abc".as_ptr(), 3, out.as_mut_ptr(), 3) };
    match (value, len, out) {
        (3., 3, [65, 66, 67]) => 1,
        (8., -1, [0, 0, 0]) => 0,
        _ => -1,
    }
}
