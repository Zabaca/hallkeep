//! Where what belongs to an outside login is sealed (ticket 44).

use hallkeep_core::{OrganizationId, OutsideLoginId};
use uuid::Uuid;

use crate::{Place, Purpose};

/// What the organization shows the other server.
pub fn outside_secret_place(organization: OrganizationId, login: OutsideLoginId) -> Place {
    Place {
        purpose: Purpose::OutsideSecret,
        owner: organization.as_uuid(),
        row: login.as_uuid(),
    }
}

/// What is kept of somebody who was sent there, under the id of its row.
pub fn outside_begun_place(login: OutsideLoginId, begun: Uuid) -> Place {
    Place {
        purpose: Purpose::OutsideBegun,
        owner: login.as_uuid(),
        row: begun,
    }
}
