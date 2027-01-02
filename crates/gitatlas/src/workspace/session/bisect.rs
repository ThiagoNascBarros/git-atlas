//! The steps of the search for the commit that brought an error. Each one is a trip, as there may be
//! changes in the way.

use gitatlas_core::vcs::engine::Carry;
use gpui_kit::Context;

use super::{RepositorySession, Trip};
use crate::views::repository::menu::BisectStep;

impl RepositorySession {
    pub fn on_bisect(&mut self, step: BisectStep, cx: &mut Context<Self>) {
        self.travel(Trip::Bisect(step), Carry::IfItFits, cx);
    }
}
