//! IPv4/IPv6 networks and interface addresses, just what the generator needs.
use std::fmt;
use std::net::IpAddr;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Net {
    pub addr: IpAddr,
    pub len: u8,
}

fn width(a: IpAddr) -> u8 {
    if a.is_ipv4() {
        32
    } else {
        128
    }
}

fn bits(a: IpAddr) -> u128 {
    match a {
        IpAddr::V4(v) => u32::from(v) as u128,
        IpAddr::V6(v) => u128::from(v),
    }
}

/// The host part of a prefix, as a bit mask.
fn host_mask(width: u8, len: u8) -> u128 {
    match width - len {
        0 => 0,
        128 => u128::MAX,
        n => (1u128 << n) - 1,
    }
}

fn from_bits(like: IpAddr, v: u128) -> IpAddr {
    match like {
        IpAddr::V4(_) => IpAddr::V4((v as u32).into()),
        IpAddr::V6(_) => IpAddr::V6(v.into()),
    }
}

/// A prefix length, or for IPv4 also a netmask (255.255.255.0) or host mask (0.0.0.255).
fn parse_len(addr: IpAddr, s: &str) -> Option<u8> {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
        return s.parse().ok().filter(|n| *n <= width(addr));
    }
    let IpAddr::V4(_) = addr else { return None };
    let m = u32::from(s.parse::<std::net::Ipv4Addr>().ok()?);
    if m.leading_ones() + m.trailing_zeros() == 32 {
        return Some(m.leading_ones() as u8);
    }
    (m.leading_zeros() + m.trailing_ones() == 32).then(|| m.leading_zeros() as u8)
}

fn split(s: &str) -> Option<(IpAddr, u8)> {
    let (a, l) = match s.split_once('/') {
        Some((a, l)) => (a, Some(l)),
        None => (s, None),
    };
    let addr: IpAddr = a.parse().ok()?;
    let len = match l {
        Some(l) => parse_len(addr, l)?,
        None => width(addr),
    };
    Some((addr, len))
}

impl Net {
    /// A network: host bits must be zero.
    pub fn parse(s: &str) -> Result<Net, String> {
        let (addr, len) =
            split(s).ok_or_else(|| format!("'{s}' does not appear to be an IPv4 or IPv6 network"))?;
        if bits(addr) & host_mask(width(addr), len) != 0 {
            return Err(format!("{s} has host bits set"));
        }
        Ok(Net { addr, len })
    }

    fn range(&self) -> (u128, u128) {
        let lo = bits(self.addr);
        (lo, lo | host_mask(width(self.addr), self.len))
    }

    pub fn contains(&self, a: IpAddr) -> bool {
        let (lo, hi) = self.range();
        a.is_ipv4() == self.addr.is_ipv4() && (lo..=hi).contains(&bits(a))
    }

    pub fn overlaps(&self, o: &Net) -> bool {
        let ((a, b), (c, d)) = (self.range(), o.range());
        self.addr.is_ipv4() == o.addr.is_ipv4() && a <= d && c <= b
    }
}

impl fmt::Display for Net {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}", self.addr, self.len)
    }
}

/// Our side of a link: an address with its prefix length.
#[derive(Clone, Copy, Debug)]
pub struct Iface {
    pub ip: IpAddr,
    pub len: u8,
}

impl Iface {
    pub fn parse(s: &str) -> Result<Iface, String> {
        let (ip, len) =
            split(s).ok_or_else(|| format!("'{s}' does not appear to be an IPv4 or IPv6 interface"))?;
        Ok(Iface { ip, len })
    }

    pub fn network(&self) -> Net {
        let lo = bits(self.ip) & !host_mask(width(self.ip), self.len);
        Net { addr: from_bits(self.ip, lo), len: self.len }
    }
}

impl fmt::Display for Iface {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}/{}", self.ip, self.len)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_print() {
        for (i, o) in [
            ("10.0.0.0/8", "10.0.0.0/8"),
            ("192.0.2.1", "192.0.2.1/32"),
            ("192.0.2.0/255.255.255.0", "192.0.2.0/24"),
            ("192.0.2.0/0.0.0.255", "192.0.2.0/24"),
            ("0.0.0.0/0", "0.0.0.0/0"),
            ("2001:db8::/32", "2001:db8::/32"),
            ("::/0", "::/0"),
        ] {
            assert_eq!(Net::parse(i).unwrap().to_string(), o);
        }
        for bad in ["", "x", "10.0.0.1/8", "10.0.0.0/33", "10.0.0.0/", "10.0.0.0/+8", "10.0.0.0/255.0.255.0", "010.0.0.0/8"] {
            assert!(Net::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn overlap_and_contains() {
        let n = |s| Net::parse(s).unwrap();
        assert!(n("10.0.0.0/8").overlaps(&n("10.1.0.0/16")));
        assert!(n("10.1.0.0/16").overlaps(&n("10.0.0.0/8")));
        assert!(!n("10.0.0.0/25").overlaps(&n("10.0.0.128/25")));
        assert!(!n("0.0.0.0/0").overlaps(&n("::/0")));
        assert!(n("0.0.0.0/0").overlaps(&n("203.0.113.0/24")));
        let i = Iface::parse("10.30.1.5/29").unwrap();
        assert_eq!(i.network().to_string(), "10.30.1.0/29");
        assert!(i.network().contains("10.30.1.6".parse().unwrap()));
        assert!(!i.network().contains("10.30.1.8".parse().unwrap()));
    }
}
