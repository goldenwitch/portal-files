// SPDX-License-Identifier: BUSL-1.1
//! The answer to an ask, as it comes to the taker.

use std::sync::Arc;

use contracts_behaviors::typed::{Awaited, End, Given, Next, stock};
use contracts_behaviors::{ConversationId, Refusal, Session};

use crate::files::{Ask, ask};
use crate::taker::TakerKinds;

/// What a taker keeps for each ask. An application names it in the type of what running its bindings returns.
pub struct TakerContext(Vec<ask::Asking>);

/// Why there is no more of an answer.
pub(crate) enum NoAnswer {
    /// The session ended.
    Lost,
    /// It ended as no answer does.
    Fault,
}

pub(crate) fn bind() -> ask::Taker<TakerContext> {
    ask::Taker::new(ask::TakerSources {
        context: Given::<TakerContext>::new(),
        asking: |said: Arc<TakerContext>, _| stock::list(said.0.clone(), ask::Asking::Go),
    })
}

/// An answer. Dropping it stops the giver sending more.
pub(crate) struct Answer<S: Session> {
    kinds: TakerKinds<S>,
    id: ConversationId,
    messages: Awaited<ask::Received>,
}

impl<S: Session> Answer<S> {
    pub(crate) async fn to(
        kinds: TakerKinds<S>,
        ask: Ask,
        said: Vec<ask::Asking>,
    ) -> Result<Self, NoAnswer> {
        let messages = kinds
            .ask
            .open_awaited_when_room(ask, TakerContext(said))
            .await;
        let messages = messages.map_err(|refusal| match refusal {
            Refusal::SessionOver | Refusal::Closed => NoAnswer::Lost,
            _ => NoAnswer::Fault,
        })?;
        Ok(Self {
            kinds,
            id: messages.id(),
            messages,
        })
    }

    pub(crate) async fn next(&mut self) -> Result<ask::Received, NoAnswer> {
        match self.messages.next().await {
            Next::Received(said) => Ok(said),
            Next::End(End::Lost) => Err(NoAnswer::Lost),
            Next::End(_) => Err(NoAnswer::Fault),
        }
    }

    pub(crate) fn stop(&self) {
        // It is refused where the conversation has ended, which is as well.
        let _ = self.kinds.cancel(self.id, "");
    }
}

impl<S: Session> Drop for Answer<S> {
    fn drop(&mut self) {
        self.stop();
    }
}
