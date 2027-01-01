// SPDX-License-Identifier: BUSL-1.1
//! The owner's computer.

use std::sync::{Arc, Mutex};

use contracts_behaviors::typed::stock;
use contracts_behaviors::{Contracted, Session, Unbound};
use portal_files::{Giver, Offer, Source, Taker, TakerContext};

use crate::sharing::{self, Offered, offers};

/// The owner's side of one session.
pub struct Owner<S: Session> {
    pub giver: Giver,
    pub offers: Arc<Mutex<Vec<Offer>>>,
    pub running: sharing::owner::Running<S, TakerContext>,
}

impl<S: Session> Owner<S> {
    /// Runs the owner's side.
    ///
    /// # Errors
    ///
    /// The side holds another contract, or is the guest's.
    pub fn run(side: Contracted<S>) -> Result<Self, Vec<Unbound>> {
        let giver = Giver::new();
        let made: Arc<Mutex<Vec<Offer>>> = Arc::default();
        let telling = made.clone();
        let running = sharing::owner::Bindings {
            offers: offers::Owner::new(offers::OwnerSources {
                context: |_| (),
                telling: move |_, _| {
                    let made = telling.lock().expect("unpoisoned");
                    let each = made.iter().map(|offer| {
                        let description = offer.description().to_bytes();
                        offers::Telling::from(Offered { description })
                    });
                    stock::list(each.collect::<Vec<_>>(), offers::Telling::Told)
                },
            }),
            from_owner: giver.bindings(),
            from_guest: Taker::<S>::bindings(),
        }
        .run(side)?;
        Ok(Self {
            giver,
            offers: made,
            running,
        })
    }

    /// Lets the guest use `source`.
    pub fn share(&self, source: &Source, name: &str) {
        let offer = self.giver.offer(source, name);
        self.offers.lock().expect("unpoisoned").push(offer);
    }

    /// Stops the guest using anything.
    pub fn stop(&self) {
        self.offers.lock().expect("unpoisoned").clear();
    }
}
