//! bgp: router-style view of the customer BGP sessions (BIRD).
use ix_bird::router::{birdc, output};
use std::process::ExitCode;

const USAGE: &str = "\
bgp - Cisco-style view of the customer BGP sessions (BIRD)
  bgp                    summary of every customer session (like \"show ip bgp summary\")
  bgp <customer>         neighbour detail                  (like \"show ip bgp neighbors X\")
  bgp <customer> rec     prefixes received + accepted/filtered (like \"... received-routes\")
  bgp <customer> adv     prefixes advertised               (like \"... advertised-routes\")
<customer> = part of the name, e.g. example (matches bgp_<service>_<customer>).
Environment: BIRDC (birdc, or /etc/bird/birdcl when it is there), options allowed, e.g. \"birdcl -s /var/run/bird.ctl\".";

struct Birdc(String);

impl Birdc {
    /// The answer without BIRD's greeting line.
    fn ask(&self, args: &[&str]) -> Result<String, String> {
        let out = output(&self.0, args)?;
        Ok(out.split_once('\n').map_or(String::new(), |(_, rest)| rest.into()))
    }

    fn sessions(&self, part: &str) -> Result<Vec<String>, String> {
        let part = part.to_lowercase();
        let list = self.ask(&["show", "protocols"])?;
        let names = list.lines().filter_map(|l| l.split_whitespace().next());
        Ok(names.filter(|n| n.starts_with("bgp_") && n.to_lowercase().contains(&part)).map(String::from).collect())
    }
}

fn row(c: [&str; 9]) {
    println!(
        "{:<28} {:<15} {:<7} {:<6} {:<12} {:<12} {:>4} {:>4} {:>4}",
        c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], c[8]
    );
}

/// The fields of one session from `show protocols all`.
#[derive(Default, Debug, PartialEq)]
struct Session {
    neighbor: String,
    peer_as: String,
    local_as: String,
    state: String,
    since: String,
    accepted: u64,
    filtered: u64,
    advertised: u64,
}

fn session(name: &str, text: &str) -> Session {
    let mut s = Session::default();
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        let word = |i: usize| w.get(i).copied().unwrap_or_default().to_string();
        let count = |i: usize| w.get(i).and_then(|n| n.parse().ok()).unwrap_or(0);
        match w[..] {
            ["Neighbor", "address:", ..] => s.neighbor = word(2),
            ["Neighbor", "AS:", ..] => s.peer_as = word(2),
            ["Local", "AS:", ..] => s.local_as = word(2),
            ["BGP", "state:", ..] => s.state = word(2),
            ["Routes:", ..] => (s.accepted, s.filtered, s.advertised) = (count(1), count(3), count(5)),
            [n, "BGP", ..] if n == name => s.since = word(4),
            _ => {}
        }
    }
    s
}

fn summary(birdc: &Birdc) -> Result<(), String> {
    row(["Session", "Neighbor", "AS", "LocAS", "State", "Since", "Rcv", "Acc", "Adv"]);
    for name in birdc.sessions("")? {
        let s = session(&name, &birdc.ask(&["show", "protocols", "all", &name])?);
        let (rcv, acc, adv) =
            ((s.accepted + s.filtered).to_string(), s.accepted.to_string(), s.advertised.to_string());
        row([&name, &s.neighbor, &s.peer_as, &s.local_as, &s.state, &s.since, &rcv, &acc, &adv]);
    }
    Ok(())
}

fn show(args: &[String]) -> Result<bool, String> {
    let birdc = Birdc(birdc());
    let (who, what) = (args.first().map_or("", |s| s), args.get(1).map_or("", |s| s));
    if what.is_empty() && who.is_empty() {
        return summary(&birdc).map(|()| true);
    }
    if !matches!(what, "" | "rec" | "adv") || who.starts_with('-') {
        return Ok(false);
    }
    for p in birdc.sessions(who)? {
        match what {
            "rec" => {
                println!("== {p} received, accepted:");
                print!("{}", birdc.ask(&["show", "route", "protocol", &p])?);
                println!("== {p} received, filtered (rejected by policy):");
                print!("{}", birdc.ask(&["show", "route", "filtered", "protocol", &p])?);
            }
            "adv" => {
                println!("== {p} advertised:");
                print!("{}", birdc.ask(&["show", "route", "export", &p])?);
            }
            _ => print!("{}", birdc.ask(&["show", "protocols", "all", &p])?),
        }
    }
    Ok(true)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match show(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("bgp: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_an_established_session() {
        let text = "\
Name       Proto      Table      State  Since         Info
bgp_cache_x BGP        ---        up     12:00:01.000  Established
  Description:    X AS64510 - CACHE - bond0.3001
  BGP state:          Established
    Neighbor address: 10.30.1.2
    Neighbor AS:      64510
    Local AS:         64500
  Channel ipv4
    Routes:         1 imported, 3 filtered, 2 exported, 1 preferred
";
        let s = session("bgp_cache_x", text);
        assert_eq!((s.neighbor.as_str(), s.peer_as.as_str(), s.local_as.as_str()), ("10.30.1.2", "64510", "64500"));
        assert_eq!((s.state.as_str(), s.since.as_str()), ("Established", "12:00:01.000"));
        assert_eq!((s.accepted, s.filtered, s.advertised), (1, 3, 2));
    }
}
