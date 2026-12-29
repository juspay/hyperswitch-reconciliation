use crate::domain::lane_processor::lane::Lane;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FlowLane {
    pub profile_id: String,
}

impl FlowLane {
    pub fn new(profile_id: String) -> Self {
        Self { profile_id }
    }
}

impl Lane for FlowLane {
    fn overlaps(&self, other_lane: &Self) -> bool {
        self == other_lane
    }
}
