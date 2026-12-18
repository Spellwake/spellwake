//! Ordinary individual-turn seven-card London mulligan protocol (CR 103.5).
//! Canonical cards, entropy and player input authority stay in the root owners.
use crate::{object_identity::ObjectId, priority::SeatId};
use std::collections::{BTreeMap, BTreeSet};
pub const HAND_SIZE: usize = 7;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MulliganChoice {
    Keep,
    Mulligan,
    /// Exile all cards from hand and draw that many cards using an opening-hand card with
    /// `Program::mulligan_exile_hand_draw` (Serum Powder).
    ExileHandAndDraw,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpeningDecision {
    Companion {
        player: SeatId,
        eligible: Vec<ObjectId>,
    },
    Declare {
        player: SeatId,
        taken: u8,
        can_mulligan: bool,
    },
    Bottom {
        player: SeatId,
        count: usize,
        hand: Vec<ObjectId>,
    },
    PregameBattlefield {
        player: SeatId,
        eligible: Vec<ObjectId>,
    },
    PregameExile {
        player: SeatId,
        count: usize,
        hand: Vec<ObjectId>,
    },
}
impl OpeningDecision {
    pub fn chooser(&self) -> SeatId {
        match self {
            Self::Companion { player, .. }
            | Self::Declare { player, .. }
            | Self::Bottom { player, .. }
            | Self::PregameBattlefield { player, .. }
            | Self::PregameExile { player, .. } => *player,
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OpeningStage {
    Companion {
        cursor: usize,
    },
    Declare {
        cursor: usize,
        requested: Vec<SeatId>,
    },
    ExileHandDraw {
        player: SeatId,
        cursor: usize,
        requested: Vec<SeatId>,
    },
    Bottom {
        cohort: Vec<SeatId>,
        cursor: usize,
        selected: BTreeMap<SeatId, Vec<ObjectId>>,
    },
    PregameBattlefield {
        cursor: usize,
        pending: Option<(SeatId, Vec<ObjectId>)>,
    },
    PregameExile {
        cursor: usize,
        player: SeatId,
        count: usize,
        pending: Option<Vec<ObjectId>>,
    },
    Complete,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpeningError {
    InvalidSetup,
    NotOpening,
    WrongStage,
    WrongReply,
    IllegalMulligan,
    InvalidBottom,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningState {
    pub(crate) stage: OpeningStage,
    pub(crate) kept: BTreeSet<SeatId>,
    pub(crate) taken: BTreeMap<SeatId, u8>,
    pub(crate) free: bool,
}
impl OpeningState {
    pub(crate) fn new(multiplayer: bool) -> Self {
        Self {
            stage: OpeningStage::Companion { cursor: 0 },
            kept: BTreeSet::new(),
            taken: BTreeMap::new(),
            free: multiplayer,
        }
    }
    pub(crate) fn remove_player(
        &mut self,
        order: &[SeatId],
        player: SeatId,
    ) -> Result<(), OpeningError> {
        let order_index = order
            .iter()
            .position(|seat| *seat == player)
            .ok_or(OpeningError::InvalidSetup)?;
        match &mut self.stage {
            OpeningStage::Companion { cursor } => {
                if order_index < *cursor {
                    *cursor -= 1;
                }
            }
            OpeningStage::Declare { cursor, requested } => {
                if order_index < *cursor {
                    *cursor -= 1;
                }
                requested.retain(|seat| *seat != player);
            }
            OpeningStage::ExileHandDraw {
                player: actor,
                cursor,
                requested,
            } => {
                if *actor == player {
                    let mut next_requested = requested.clone();
                    next_requested.retain(|seat| *seat != player);
                    let next_cursor = if order_index < *cursor {
                        *cursor - 1
                    } else {
                        *cursor
                    };
                    self.stage = OpeningStage::Declare {
                        cursor: next_cursor,
                        requested: next_requested,
                    };
                } else {
                    if order_index < *cursor {
                        *cursor -= 1;
                    }
                    requested.retain(|seat| *seat != player);
                }
            }
            OpeningStage::Bottom {
                cohort,
                cursor,
                selected,
            } => {
                if let Some(index) = cohort.iter().position(|seat| *seat == player) {
                    if index < *cursor {
                        *cursor -= 1;
                    }
                    cohort.remove(index);
                }
                selected.remove(&player);
            }
            OpeningStage::PregameBattlefield { cursor, pending } => {
                if order_index < *cursor {
                    *cursor -= 1;
                }
                if pending.as_ref().is_some_and(|(seat, _)| *seat == player) {
                    *pending = None;
                }
            }
            OpeningStage::PregameExile {
                cursor,
                player: seat,
                ..
            } => {
                if *seat == player {
                    let next_cursor = *cursor;
                    self.stage = OpeningStage::PregameBattlefield {
                        cursor: next_cursor,
                        pending: None,
                    };
                } else if order_index < *cursor {
                    *cursor -= 1;
                }
            }
            OpeningStage::Complete => return Err(OpeningError::WrongStage),
        }
        self.kept.remove(&player);
        self.taken.remove(&player);
        Ok(())
    }
    pub fn complete(&self) -> bool {
        self.stage == OpeningStage::Complete
    }
    pub fn kept(&self, player: SeatId) -> bool {
        self.kept.contains(&player)
    }
    pub fn mulligans_taken(&self, player: SeatId) -> u8 {
        *self.taken.get(&player).unwrap_or(&0)
    }
    pub fn has_free_mulligan(&self) -> bool {
        self.free
    }
    pub fn charged(&self, player: SeatId) -> usize {
        usize::from(
            self.mulligans_taken(player)
                .saturating_sub(u8::from(self.free)),
        )
    }
    pub fn can_mulligan(&self, player: SeatId) -> bool {
        !self.kept(player) && self.charged(player) < HAND_SIZE
    }
}
