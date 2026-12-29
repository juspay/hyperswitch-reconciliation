use crate::domain::lane_processor::lane::Lane;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkingLane {
    pub account_id: String,
}

impl LinkingLane {
    pub fn new(account_id: String) -> Self {
        Self { account_id }
    }
}

impl Lane for LinkingLane {
    fn overlaps(&self, other_lane: &Self) -> bool {
        self == other_lane
    }
}
