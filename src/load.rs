//! Reads services.yaml and the customer files, and checks each of them on its own.
use crate::net::{Iface, Net};
use std::collections::{BTreeMap, BTreeSet};
use std::net::IpAddr;
use std::path::Path;
use yaml_rust2::{Yaml, YamlLoader};

pub type Res<T> = Result<T, String>;

pub struct Service {
    pub local_as: Option<i64>,
    pub nexthop: Option<String>,
    pub sources: Vec<Net>,
    pub announce: Vec<Net>,
}

pub struct Services {
    pub by_name: BTreeMap<String, Service>,
    pub deny: Vec<Net>,
    pub reserved: BTreeSet<i64>,
}

pub struct Bgp {
    pub peer_as: i64,
    pub local_as: i64,
    pub max_prefix: Option<i64>,
    pub fallback: bool,
}

pub struct Lane {
    pub service: String,
    pub table: i64,
    pub vlan: i64,
    pub parentif: String,
    pub local: Iface,
    pub peer: IpAddr,
    pub rate: String,
    /// None = a static lane.
    pub bgp: Option<Bgp>,
}

pub struct Customer {
    pub name: String,
    pub slug: String,
    pub prefixes: Vec<Net>,
    pub lanes: Vec<Lane>,
}

pub fn slug(text: &str) -> String {
    text.to_lowercase().chars().filter(|c| c.is_ascii_lowercase() || c.is_ascii_digit()).collect()
}

// ---------------------------------------------------------------- YAML helpers

fn read(path: &str) -> Res<Yaml> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let docs = YamlLoader::load_from_str(&text).map_err(|e| format!("{path}: {e}"))?;
    match docs.len() {
        0 => Ok(Yaml::Null),
        1 => Ok(docs.into_iter().next().unwrap_or(Yaml::Null)),
        _ => Err(format!("{path}: more than one YAML document")),
    }
}

/// The value of a key, also through a merge key (`<<: *defaults`). None when the key is absent.
fn get<'a>(y: &'a Yaml, key: &str) -> Option<&'a Yaml> {
    let h = y.as_hash()?;
    if let Some(v) = h.get(&Yaml::String(key.into())) {
        return Some(v);
    }
    match h.get(&Yaml::String("<<".into()))? {
        Yaml::Array(list) => list.iter().find_map(|m| get(m, key)),
        m => get(m, key),
    }
}

/// Absent, null, empty, 0 and false all mean "not set".
fn set<'a>(y: &'a Yaml, key: &str) -> Option<&'a Yaml> {
    get(y, key).filter(|v| match v {
        Yaml::Null | Yaml::BadValue | Yaml::Boolean(false) | Yaml::Integer(0) => false,
        Yaml::String(s) => !s.is_empty(),
        Yaml::Real(_) => v.as_f64() != Some(0.0),
        Yaml::Array(a) => !a.is_empty(),
        Yaml::Hash(h) => !h.is_empty(),
        _ => true,
    })
}

fn text(y: &Yaml, what: &str) -> Res<String> {
    Ok(match y {
        Yaml::String(s) | Yaml::Real(s) => s.clone(),
        Yaml::Integer(i) => i.to_string(),
        Yaml::Boolean(b) => b.to_string(),
        Yaml::Null => "none".into(),
        _ => return Err(format!("{what}: expected a single value")),
    })
}

fn int(y: &Yaml, what: &str) -> Res<i64> {
    match y {
        Yaml::Integer(i) => Ok(*i),
        Yaml::String(s) => s.trim().parse().map_err(|_| format!("{what}: {s} is not a whole number")),
        _ => Err(format!("{what}: not a whole number")),
    }
}

fn list<'a>(y: Option<&'a Yaml>, what: &str) -> Res<&'a [Yaml]> {
    match y {
        None => Ok(&[]),
        Some(Yaml::Array(a)) => Ok(a),
        Some(_) => Err(format!("{what}: must be a list")),
    }
}

fn nets(y: Option<&Yaml>, list_name: &str, what: &str) -> Res<Vec<Net>> {
    list(y, list_name)?
        .iter()
        .map(|v| {
            let s = text(v, what)?;
            Net::parse(&s).map_err(|e| format!("{what}: {s} is not a valid network ({e})"))
        })
        .collect()
}

fn mapping(y: &Yaml, what: &str) -> Res<()> {
    match y {
        Yaml::Hash(_) | Yaml::Null => Ok(()),
        _ => Err(format!("{what}: must be a mapping")),
    }
}

// ---------------------------------------------------------------- services.yaml

pub fn services(path: &str) -> Res<Services> {
    let doc = read(path)?;
    mapping(&doc, path)?;
    let mut by_name = BTreeMap::new();
    if let Some(all) = set(&doc, "services") {
        mapping(all, "services")?;
        for (k, s) in all.as_hash().into_iter().flatten() {
            let name = text(k, "service name")?.to_uppercase();
            let sources = nets(set(s, "sources"), &format!("service {name}: sources"), &format!("service {name} source"))?;
            if sources.is_empty() {
                return Err(format!("service {name}: sources missing"));
            }
            let announce = match set(s, "announce") {
                Some(a) => nets(Some(a), &format!("service {name}: announce"), &format!("service {name} announce"))?,
                None => sources.clone(),
            };
            let local_as = set(s, "local_as").map(|v| int(v, &format!("service {name} local_as"))).transpose()?;
            let nexthop = set(s, "nexthop").map(|v| text(v, &format!("service {name} nexthop"))).transpose()?;
            by_name.insert(name, Service { local_as, nexthop, sources, announce });
        }
    }
    let deny = nets(set(&doc, "deny"), "deny", "deny")?;
    let mut reserved = BTreeSet::from([0, 253, 254, 255]);
    for t in list(set(&doc, "reserved_tables"), "reserved_tables")? {
        reserved.insert(int(t, "reserved_tables")?);
    }
    Ok(Services { by_name, deny, reserved })
}

// ---------------------------------------------------------------- one customer

pub fn customer(path: &str, services: &Services) -> Res<Customer> {
    let c = read(path)?;
    mapping(&c, path)?;
    let name = match set(&c, "name") {
        Some(n) => text(n, &format!("{path}: name"))?,
        None => Path::new(path).file_stem().unwrap_or_default().to_string_lossy().into_owned(),
    };
    let slug = match set(&c, "slug") {
        Some(s) => slug(&text(s, &format!("{path}: slug"))?),
        None => slug(&name),
    };
    if slug.is_empty() {
        return Err(format!("{path}: empty slug"));
    }
    let prefixes = nets(set(&c, "prefixes"), &format!("{name}: prefixes"), &format!("{name} prefix"))?;
    if prefixes.is_empty() {
        return Err(format!("{name}: prefixes missing"));
    }
    let lanes = list(set(&c, "lanes"), &format!("{name}: lanes"))?
        .iter()
        .enumerate()
        .map(|(i, l)| lane(l, &format!("{name} lane {}", i + 1), services))
        .collect::<Res<Vec<_>>>()?;
    if lanes.is_empty() {
        return Err(format!("{name}: no lanes"));
    }
    Ok(Customer { name, slug, prefixes, lanes })
}

fn lane(l: &Yaml, at: &str, services: &Services) -> Res<Lane> {
    let need = |k: &str| get(l, k).ok_or_else(|| format!("{at}: {k} missing"));
    let or = |k: &str, default: &str| get(l, k).map_or(Ok(default.to_string()), |v| text(v, &format!("{at}: {k}")));

    let service = or("service", "")?.to_uppercase();
    let svc = services.by_name.get(&service).ok_or_else(|| format!("{at}: unknown service '{service}'"))?;
    let local = Iface::parse(&text(need("local")?, &format!("{at}: local"))?).map_err(|e| format!("{at}: {e}"))?;
    let peer = text(need("peer")?, &format!("{at}: peer"))?;
    let peer: IpAddr =
        peer.parse().map_err(|_| format!("{at}: '{peer}' does not appear to be an IPv4 or IPv6 address"))?;
    if !local.network().contains(peer) || peer == local.ip {
        return Err(format!("{at}: peer {peer} must be another address inside {}", local.network()));
    }
    let bgp = match or("routing", "static")?.to_lowercase().as_str() {
        "static" => None,
        "bgp" => Some(bgp(set(l, "bgp").unwrap_or(&Yaml::Null), at, svc)?),
        _ => return Err(format!("{at}: routing must be static or bgp")),
    };
    Ok(Lane {
        table: int(need("table")?, &format!("{at}: table"))?,
        vlan: int(need("vlan")?, &format!("{at}: vlan"))?,
        parentif: or("parentif", "bond0")?,
        rate: text(need("rate")?, &format!("{at}: rate"))?,
        service,
        local,
        peer,
        bgp,
    })
}

fn bgp(b: &Yaml, at: &str, svc: &Service) -> Res<Bgp> {
    mapping(b, &format!("{at}: bgp"))?;
    let peer_as = match get(b, "peer_as") {
        Some(Yaml::Integer(n)) if *n >= 0 => *n,
        Some(Yaml::String(s)) if s.bytes().all(|c| c.is_ascii_digit()) => {
            s.parse().map_err(|_| format!("{at}: bgp.peer_as missing"))?
        }
        _ => return Err(format!("{at}: bgp.peer_as missing")),
    };
    let local_as = match set(b, "local_as") {
        Some(v) => int(v, &format!("{at}: bgp.local_as"))?,
        None => svc.local_as.ok_or_else(|| format!("{at}: no local AS (set bgp.local_as or the service local_as)"))?,
    };
    let max_prefix = set(b, "max_prefix").map(|v| int(v, &format!("{at}: bgp.max_prefix"))).transpose()?;
    let fallback = match get(b, "fallback") {
        Some(v) => text(v, &format!("{at}: bgp.fallback"))?.to_lowercase() == "static",
        None => true,
    };
    Ok(Bgp { peer_as, local_as, max_prefix, fallback })
}
