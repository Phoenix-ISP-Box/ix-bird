//! Checks across all customers: nothing may overlap. Reports every problem at once.
use crate::load::{Customer, Services};
use crate::net::Net;
use std::collections::{BTreeMap, BTreeSet};

pub fn validate(customers: &[Customer], services: &Services) -> Result<(), String> {
    let mut errors = BTreeSet::new();
    let (mut slugs, mut tables, mut vlans) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let mut links: Vec<(Net, &str)> = Vec::new();
    let mut owners: BTreeMap<&str, Vec<(Net, &str)>> = BTreeMap::new();

    for c in customers {
        let name = c.name.as_str();
        if let Some(other) = slugs.insert(c.slug.as_str(), name) {
            errors.insert(format!("slug {} used by {other} and {name}", c.slug));
        }
        for p in &c.prefixes {
            for d in services.deny.iter().filter(|d| p.overlaps(d)) {
                errors.insert(format!("{name}: prefix {p} overlaps denied {d}"));
            }
            if p.len == 0 {
                errors.insert(format!("{name}: default route is never a customer prefix"));
            }
        }
        for l in &c.lanes {
            let t = l.table;
            if services.reserved.contains(&t) || !(1..=1 << 31).contains(&t) {
                errors.insert(format!("{name}: table {t} is reserved"));
            }
            if let Some(other) = tables.insert(t, name) {
                errors.insert(format!("table {t} used by {other} and {name}"));
            }
            if let Some(other) = vlans.insert((l.parentif.as_str(), l.vlan), name) {
                errors.insert(format!("vlan {}.{} used by {other} and {name}", l.parentif, l.vlan));
            }
            let link = l.local.network();
            for (other, who) in links.iter().filter(|(o, _)| link.overlaps(o)) {
                errors.insert(format!("{name}: link {link} overlaps {who}'s {other}"));
            }
            match links.iter_mut().find(|(o, _)| *o == link) {
                Some(seen) => seen.1 = name,
                None => links.push((link, name)),
            }
            let svc = &services.by_name[&l.service];
            let taken = owners.entry(l.service.as_str()).or_default();
            for p in &c.prefixes {
                for cache in svc.sources.iter().chain(&svc.announce).filter(|n| p.overlaps(n)) {
                    errors.insert(format!("{name}: prefix {p} overlaps {} cache {cache}", l.service));
                }
                if l.bgp.is_some() && p.len > 24 {
                    errors.insert(format!("{name}: BGP prefix {p} longer than /24"));
                }
                for (q, who) in taken.iter().filter(|(q, who)| *who != name && p.overlaps(q)) {
                    errors.insert(format!("{name}: prefix {p} overlaps {who}'s {q} on {}", l.service));
                }
            }
            taken.extend(c.prefixes.iter().map(|p| (*p, name)));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.into_iter().collect::<Vec<_>>().join("\n"))
    }
}
