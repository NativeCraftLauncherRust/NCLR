// Compile the production resolver/cache with a deterministic address parser
// and either a two-adapter fixture or the prepared Horizon protocol stack.
#[cfg(not(feature = "wire"))]
const NATIVE: i32 = 779;
#[cfg(feature = "wire")]
use horizon_protocol::{PROTOCOL_VERSION as NATIVE, adapter::pre_config::supported};
#[cfg(feature = "wire")]
pub fn fallback() -> i32 {
    choose(true, None, || None).unwrap()
}
#[cfg(not(feature = "wire"))]
fn supported(protocol: i32) -> bool {
    matches!(protocol, 777 | 779)
}
#[cfg(feature = "wire")]
use horizon_protocol::servers;
#[cfg(not(feature = "wire"))]
mod servers {
    pub fn parse_address(address: &str) -> Option<(&str, u16)> {
        Some((address, 25565))
    }
}
include!(concat!(env!("OUT_DIR"), "/network.rs"));

pub fn check_and_end(protocol: i32) {
    assert_eq!(network_session().1, protocol);
    let other = if protocol == 777 { 779 } else { 777 };
    assert_eq!(choose(false, Some(other), || panic!()), Ok(protocol));
    assert_eq!(choose(true, Some(other), || panic!()), Ok(other));
    assert!(choose(true, Some(-1), || panic!()).is_err());
    assert_eq!(choose(true, None, || None), Ok(protocol));
    assert_eq!(choose(true, None, || Some(-1)), Ok(protocol));
    assert_eq!(choose(true, None, || Some(other)), Ok(other));
    let address = "example.invalid";
    assert_eq!(reported(address), None);
    let ticket = begin(address);
    report(address, ticket, other.into());
    assert_eq!(reported(address), Some(other));
    let late = begin("late.invalid");
    assert!(
        choose(true, None, || {
            crate::baseline_rules::clear();
            Some(other)
        })
        .is_err()
    );
    assert_eq!(reported(address), None);
    let next = begin("late.invalid");
    report("late.invalid", late, other.into());
    assert_eq!(reported("late.invalid"), None);
    report("late.invalid", next, protocol.into());
    assert_eq!(reported("late.invalid"), Some(protocol));
}
