//! Pure reducer and read-only view contracts (RFC-0001 §3.3).

use collet_term::SemanticTokens;

use crate::grid::CellGrid;
use crate::surface::{CursorPlacement, ViewportGeom};

/// Pure state transition function: `(State, Event) -> (State, Vec<Action>)`.
pub trait Reducer {
    type State;
    type Event;
    type Action;

    /// Advance state purely in response to `event`, returning typed edge actions.
    fn reduce(state: Self::State, event: Self::Event) -> (Self::State, Vec<Self::Action>);
}

/// Read-only frame projection contract: paint never mutates domain state `&S`.
pub trait View<S> {
    /// Project `state` into `grid` using `tokens`, returning final cursor placement.
    fn paint(
        state: &S,
        geom: ViewportGeom,
        tokens: &SemanticTokens,
        grid: &mut CellGrid,
    ) -> CursorPlacement;
}
