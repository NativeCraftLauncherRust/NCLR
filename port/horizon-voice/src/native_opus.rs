//! Official libopus backend. Each state has a single owning thread.
use std::ffi::c_void;
unsafe extern "C" {
    fn opus_encoder_create(rate: i32, channels: i32, application: i32, error: *mut i32) -> *mut c_void;
    fn opus_encoder_destroy(state: *mut c_void);
    fn opus_encoder_ctl(state: *mut c_void, request: i32, ...) -> i32;
    fn opus_encode_float(state: *mut c_void, pcm: *const f32, frames: i32, out: *mut u8, capacity: i32) -> i32;
    fn opus_decoder_create(rate: i32, channels: i32, error: *mut i32) -> *mut c_void;
    fn opus_decoder_destroy(state: *mut c_void);
    fn opus_decode_float(state: *mut c_void, packet: *const u8, bytes: i32, pcm: *mut f32, frames: i32, fec: i32) -> i32;
}
pub struct NativeEncoder(*mut c_void);
// libopus states may move between threads, but are never shared or used concurrently.
unsafe impl Send for NativeEncoder {}
impl NativeEncoder {
    pub fn new() -> Result<Self, String> {
        let mut error = 0;
        let state = unsafe { opus_encoder_create(48000, 1, 2048, &mut error) };
        if state.is_null() || error != 0 { return Err(format!("opus encoder: {error}")); }
        let encoder = Self(state);
        for (request, value) in [(4002, 64000), (4010, 3), (4006, 1)] {
            let error = unsafe { opus_encoder_ctl(state, request, value) };
            if error != 0 { return Err(format!("opus ctl: {error}")); }
        }
        Ok(encoder)
    }
    pub fn encode(&mut self, pcm: &[f32], out: &mut [u8]) -> Result<usize, String> {
        let n = unsafe { opus_encode_float(self.0, pcm.as_ptr(), pcm.len() as i32, out.as_mut_ptr(), out.len() as i32) };
        if n < 0 { Err(format!("opus encode: {n}")) } else { Ok(n as usize) }
    }
}
impl Drop for NativeEncoder { fn drop(&mut self) { unsafe { opus_encoder_destroy(self.0) } } }
pub struct NativeDecoder(*mut c_void);
unsafe impl Send for NativeDecoder {}
impl NativeDecoder {
    pub fn new() -> Result<Self, String> {
        let mut error = 0;
        let state = unsafe { opus_decoder_create(48000, 1, &mut error) };
        if state.is_null() || error != 0 { Err(format!("opus decoder: {error}")) } else { Ok(Self(state)) }
    }
    pub fn decode(&mut self, packet: &[u8], pcm: &mut [f32]) -> Result<usize, String> {
        let n = unsafe { opus_decode_float(self.0, packet.as_ptr(), packet.len() as i32, pcm.as_mut_ptr(), pcm.len() as i32, 0) };
        if n < 0 { Err(format!("opus decode: {n}")) } else { Ok(n as usize) }
    }
}
impl Drop for NativeDecoder { fn drop(&mut self) { unsafe { opus_decoder_destroy(self.0) } } }
