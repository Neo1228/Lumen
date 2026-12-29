//! Dragging a card between the lanes of a board: the agent dashboard, a bot's items and a
//! GitHub project board. Each board's view registers, every frame, which element keys are lanes
//! and which are cards; a press on a registered card starts the drag, the hovered key names the
//! lane it would land in, and releasing over another lane moves the card there.

use std::cell::RefCell;
use std::collections::HashMap;

use crate::State;
use crate::dashboard::DashboardLane;

/// The boards that take card drags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Board {
    /// Workspace cards by agent state.
    Dashboard,
    /// A GitHub project board, columns are the board field's options.
    Projects,
    /// A bot's work items by status.
    Items,
}

/// What one element key means to a board.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Spot {
    board: Board,
    /// The lane the element is, or the lane the card sits in.
    lane: String,
    /// The card id; `None` for a lane.
    card: Option<String>,
}

/// The registry the views fill and the pointer code reads.
#[derive(Debug, Default)]
pub(crate) struct BoardSpots {
    spots: RefCell<HashMap<String, Spot>>,
}

/// A card drag in progress.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum CardDrag {
    /// Pressed on a card at `start`; not yet past the drag slop.
    Pressed {
        board: Board,
        card: String,
        lane: String,
        start: (f32, f32),
    },
    /// Carrying the card; `over` is the lane under the pointer and `over_card` the card under
    /// the pointer (a within-lane reorder target).
    Moving {
        board: Board,
        card: String,
        lane: String,
        over: Option<String>,
        over_card: Option<String>,
    },
}

/// What a view needs to draw a drag: the card in hand and the lane it would drop into.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardDragView {
    pub board: Board,
    pub card: String,
    /// The lane under the pointer, if it differs from the card's own.
    pub over: Option<String>,
    /// The card under the pointer, when dropping on it would reorder within the lane.
    pub over_card: Option<String>,
}

impl State {
    /// Forget the keys registered for `board` (call before registering the frame's lanes).
    pub fn kanban_reset(&self, board: Board) {
        self.layout
            .board_spots
            .spots
            .borrow_mut()
            .retain(|_, spot| spot.board != board);
    }

    /// Mark `key` as the lane `lane` of `board`.
    pub fn kanban_lane(&self, key: &str, board: Board, lane: &str) {
        self.layout.board_spots.spots.borrow_mut().insert(
            key.to_owned(),
            Spot {
                board,
                lane: lane.to_owned(),
                card: None,
            },
        );
    }

    /// Mark `key` as the card `card`, which sits in `lane` of `board`.
    pub fn kanban_card(&self, key: &str, board: Board, lane: &str, card: &str) {
        self.layout.board_spots.spots.borrow_mut().insert(
            key.to_owned(),
            Spot {
                board,
                lane: lane.to_owned(),
                card: Some(card.to_owned()),
            },
        );
    }

    fn board_spot(&self, key: &str) -> Option<Spot> {
        self.layout.board_spots.spots.borrow().get(key).cloned()
    }

    /// The card drag that has moved past the slop, if any.
    #[must_use]
    pub fn kanban_drag(&self) -> Option<CardDragView> {
        match &self.layout.drag {
            crate::drag::Drag::Card(CardDrag::Moving {
                board,
                card,
                lane,
                over,
                over_card,
            }) => Some(CardDragView {
                board: *board,
                card: card.clone(),
                over: over.clone().filter(|over| over != lane),
                over_card: over_card.clone(),
            }),
            _ => None,
        }
    }

    /// Start a card drag when `key` is a registered card. True when it was.
    pub(crate) fn kanban_press(&mut self, key: &str, start: (f32, f32)) -> bool {
        let Some(Spot {
            board,
            lane,
            card: Some(card),
        }) = self.board_spot(key)
        else {
            return false;
        };
        self.layout.drag = crate::drag::Drag::Card(CardDrag::Pressed {
            board,
            card,
            lane,
            start,
        });
        true
    }

    /// The lane and card under the pointer for a card drag of `board` (`card` is the one carried).
    fn kanban_target_under(&self, board: Board, card: &str) -> (Option<String>, Option<String>) {
        let Some(spot) = self
            .frame
            .hovered
            .as_deref()
            .and_then(|key| self.board_spot(key))
        else {
            return (None, None);
        };
        if spot.board != board {
            return (None, None);
        }
        let target = spot.card.filter(|target| target != card);
        (Some(spot.lane), target)
    }

    /// Recompute the lane and card a moving card drag would drop onto. True when either changed.
    pub(crate) fn update_card_drag(&mut self) -> bool {
        let crate::drag::Drag::Card(CardDrag::Moving { board, card, .. }) = &self.layout.drag
        else {
            return false;
        };
        let (board, card) = (*board, card.clone());
        let (next_lane, next_card) = self.kanban_target_under(board, &card);
        let crate::drag::Drag::Card(CardDrag::Moving {
            over, over_card, ..
        }) = &mut self.layout.drag
        else {
            return false;
        };
        let changed = *over != next_lane || *over_card != next_card;
        *over = next_lane;
        *over_card = next_card;
        changed
    }

    /// Move `card` of `board` into `lane`. True when something moved.
    pub fn kanban_move(&mut self, board: Board, card: &str, lane: &str) -> bool {
        match board {
            Board::Dashboard => DashboardLane::ALL
                .into_iter()
                .find(|candidate| candidate.key() == lane)
                .is_some_and(|lane| self.dashboard_move_to(card, lane)),
            Board::Items => lumen_bots::ItemStatus::ALL
                .into_iter()
                .find(|status| status.slug() == lane)
                .is_some_and(|status| self.bots_set_item_status(card, status)),
            Board::Projects => self.projects_move_card(card, lane),
        }
    }

    /// A card drag was released over `over` / `over_card`: drop it there.
    pub(crate) fn finish_card_drag(
        &mut self,
        board: Board,
        card: &str,
        lane: &str,
        over: Option<String>,
        over_card: Option<String>,
    ) {
        if let Some(target) = over.filter(|target| target != lane) {
            self.kanban_move(board, card, &target);
        } else if let Some(target_card) = over_card.filter(|target| target != card) {
            self.kanban_reorder(board, card, &target_card);
        }
    }

    /// Reorder `card` before `before` inside its own lane. Only project boards take an order;
    /// the other boards ignore it.
    pub fn kanban_reorder(&mut self, board: Board, card: &str, before: &str) -> bool {
        match board {
            Board::Projects => self.projects_reorder_card(card, before),
            Board::Dashboard | Board::Items => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::State;
    use crate::dashboard::DashboardLane;
    use crate::kanban::Board;

    #[test]
    fn unregistered_keys_do_not_start_a_drag_and_reset_forgets_a_board() {
        let dir = lumen_common::testutil::temp_dir("kanban");
        let mut state = State::new_with_data_dir(dir.join("data"));
        assert!(!state.kanban_press("nothing", (0.0, 0.0)));
        state.kanban_card("c.1", Board::Items, "open", "i1");
        state.kanban_lane("l.open", Board::Items, "open");
        state.kanban_card("d.1", Board::Dashboard, "idle", "/w");
        assert!(state.kanban_press("c.1", (1.0, 1.0)));
        assert!(
            !state.kanban_press("l.open", (1.0, 1.0)),
            "a lane is not a card"
        );
        state.kanban_reset(Board::Items);
        assert!(!state.kanban_press("c.1", (1.0, 1.0)));
        assert!(
            state.kanban_press("d.1", (1.0, 1.0)),
            "other boards keep their keys"
        );
        assert!(state.kanban_drag().is_none(), "pressed is not yet moving");
        let _ = DashboardLane::ALL;
    }
}
