// SPDX-License-Identifier: BUSL-1.1
//! The guest's computer.

use contracts_behaviors::typed::Next;
use contracts_behaviors::{Contracted, Session, Unbound};
use portal_files::{Description, Giver, Taker, TakerContext};

use crate::sharing::{self, Ask, offers};

/// The guest's side of one session.
pub struct Guest<S: Session> {
    pub taker: Taker<S>,
    pub giver: Giver,
    pub running: sharing::guest::Running<S, (), TakerContext>,
}

impl<S: Session> Guest<S> {
    /// Runs the guest's side.
    ///
    /// # Errors
    ///
    /// The side holds another contract, or is the owner's.
    pub fn run(side: Contracted<S>) -> Result<Self, Vec<Unbound>> {
        let giver = Giver::new();
        let running = sharing::guest::Bindings {
            offers: offers::Guest::new(),
            from_owner: Taker::<S>::bindings(),
            from_guest: giver.bindings(),
        }
        .run(side)?;
        Ok(Self {
            taker: Taker::new(running.from_owner.clone()),
            giver,
            running,
        })
    }

    /// What the owner offers now, as far as it says before the session ends.
    pub async fn offers(&self) -> Vec<Description> {
        let mut offers = Vec::new();
        let Ok(mut told) = self.running.offers.open_awaited_when_room(Ask, ()).await else {
            return offers;
        };
        while let Next::Received(offers::Received::Offered(offered)) = told.next().await {
            offers.extend(Description::from_bytes(&offered.description));
        }
        offers
    }
}
