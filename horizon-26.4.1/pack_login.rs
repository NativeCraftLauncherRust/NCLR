/// The adapter normalizes older profiles to the 26.3 layout. Modern
/// LoginFinished has an additional options byte and uses the native codec.
pub fn legacy_finished(
    payload: &[u8],
) -> horizon_protocol::Result<(horizon_protocol::packets::login::GameProfile, u128)> {
    use horizon_protocol::buf::{Codec, Reader};
    let mut reader = Reader::new(payload);
    let profile = horizon_protocol::packets::login::GameProfile::read(&mut reader)?;
    let session = reader.uuid()?;
    if reader.remaining() != 0 {
        return Err(horizon_protocol::Error::new("trailing legacy login data"));
    }
    Ok((profile, session))
}
