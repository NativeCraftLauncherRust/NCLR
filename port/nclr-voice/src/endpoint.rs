//! Simple Voice Chat 2.6.28 InitializationData.parseAddress.
//! The secret advertises the voice port separately from the optional public
//! address. Borrow the fields, and never resolve names on the game thread.
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

pub(super) fn parse<'a>(game: &'a str, port: u16, advertised: &'a str) -> (&'a str, u16) {
    let default = (game, port);
    if advertised.is_empty() {
        return default;
    }
    if let Ok(n) = advertised.parse::<i32>() {
        return (
            game,
            u16::try_from(n).ok().filter(|&p| p != 0).unwrap_or(port),
        );
    }
    // The Java client reads the authority of "voicechat://" + advertised.
    // An invalid authority does not replace the game host or the server port.
    if advertised
        .bytes()
        .any(|b| b.is_ascii_control() || b == b' ')
    {
        return default;
    }
    let authority = advertised.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority
        .split_once('@')
        .map_or(authority, |(_, host)| host);
    let (host, suffix) = if let Some(bracketed) = authority.strip_prefix('[') {
        let Some((ip, tail)) = bracketed.split_once(']') else {
            return default;
        };
        if ip.parse::<Ipv6Addr>().is_err() {
            return default;
        }
        (ip, tail)
    } else {
        let end = authority.find(':').unwrap_or(authority.len());
        let (name, tail) = authority.split_at(end);
        if !valid_name(name) {
            return default;
        }
        (name, tail)
    };
    match suffix {
        "" | ":" => (host, port),
        _ => match suffix
            .strip_prefix(':')
            .filter(|s| s.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|s| s.parse::<u16>().ok())
        {
            Some(0) => (host, port),
            Some(p) => (host, p),
            None => default,
        },
    }
}

fn valid_name(name: &str) -> bool {
    if name.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    let name = name.strip_suffix('.').unwrap_or(name);
    if name.is_empty() || name.len() > 253 {
        return false;
    }
    // Do not pass ambiguous numeric IPv4 forms to the system resolver.
    if let Some((_, tld)) = name.rsplit_once('.') {
        if !tld.starts_with(|c: char| c.is_ascii_alphabetic()) {
            return false;
        }
    }
    if name.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    name.split('.').all(|label| {
        (1..=63).contains(&label.len())
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}

// Check the actual resolved IP, including IPv4 mapped into IPv6. A different
// server may advertise a relay, but may not redirect audio to device services.
pub(super) fn allowed(game: &str, addr: SocketAddr) -> bool {
    let ip = addr.ip().to_canonical();
    if ip.is_unspecified() || ip.is_multicast() || ip == IpAddr::V4(Ipv4Addr::BROADCAST) {
        return false;
    }
    !ip.is_loopback()
        || game.trim_end_matches('.').eq_ignore_ascii_case("localhost")
        || game
            .parse::<IpAddr>()
            .is_ok_and(|host| host.to_canonical().is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_voice_host_overrides() {
        let game = "mc.example.org";
        for (s, host, port) in [
            ("", game, 24454),
            ("31200", game, 31200),
            ("65535", game, 65535),
            ("0", game, 24454),
            ("-1", game, 24454),
            ("65536", game, 24454),
            ("relay.example.org", "relay.example.org", 24454),
            ("voice.example.org:31200", "voice.example.org", 31200),
            ("mc.example.org:31200", game, 31200),
            ("192.0.2.4:31200", "192.0.2.4", 31200),
            ("[2001:db8::1]", "2001:db8::1", 24454),
            ("[2001:db8::1]:31200", "2001:db8::1", 31200),
            ("relay.example.org:0", "relay.example.org", 24454),
            ("relay.example.org:", "relay.example.org", 24454),
            ("relay.example.org:bad", game, 24454),
            (":31200", game, 24454),
            ("[bad]:31200", game, 24454),
            ("bad host:31200", game, 24454),
            ("host:65536", game, 24454),
            ("host\0.example.org", game, 24454),
            ("bad_name", game, 24454),
        ] {
            assert_eq!(parse(game, 24454, s), (host, port), "{s}");
        }
    }

    #[test]
    fn resolved_address_guards() {
        for dst in [
            "0.0.0.0:1",
            "[::]:2",
            "255.255.255.255:4",
            "224.0.0.1:5",
            "[ff02::1]:6",
            "127.0.0.1:7",
            "[::ffff:127.0.0.1]:8",
            "[::1]:9",
        ] {
            assert!(!allowed("mc.example.org", dst.parse().unwrap()), "{dst}");
        }
        assert!(allowed("localhost", "[::1]:24454".parse().unwrap()));
        assert!(allowed("127.0.0.1", "127.0.0.1:24454".parse().unwrap()));
        assert!(allowed(
            "mc.example.org",
            "192.0.2.5:31200".parse().unwrap()
        ));
    }
}
