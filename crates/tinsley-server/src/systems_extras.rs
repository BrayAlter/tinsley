//! Additional gameplay system handlers.

use crate::progression_net::Ctx;

pub fn handle(_cmd: u32, _body: &[u8], _ctx: &mut Ctx) -> Option<(u32, Vec<u8>)> {
    None
}
