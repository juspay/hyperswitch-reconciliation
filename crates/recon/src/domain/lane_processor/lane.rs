use std::fmt::Debug;

pub trait Lane: Clone + Debug + Ord + Send + Sync + 'static {
    fn overlaps(&self, other_lane: &Self) -> bool;
}
