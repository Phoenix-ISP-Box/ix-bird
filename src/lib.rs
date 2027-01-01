//! ix-bird: per-customer lanes on a Linux IX router, Static or BGP (BIRD 2).
//!
//! A lane = one customer x one service: its own VLAN, point-to-point subnet, kernel routing table and shaper.
//! Traffic from the service (cache) is matched by SOURCE (`ip rule from <service source> table <lane table>`),
//! so each lane's table only needs routes to that customer. Static lanes get those routes from the shell file;
//! BGP lanes get them from BIRD, which writes only that table.
pub mod load;
pub mod net;
pub mod render;
pub mod router;
pub mod validate;
