use crate::gate::TargetKind;

/// Idle review warns one minute before it is discarded.
pub const REVIEW_WARN_MS: u64 = 240_000;
/// Review text is dropped after five idle minutes.
pub const REVIEW_EXPIRE_MS: u64 = 300_000;

/// Opaque field identity captured before a write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FocusSnapshot {
    pub window: u64,
    pub field: u64,
    pub target: TargetKind,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delivery {
    Insert,
    CopyOnly,
    Discard,
}

/// Recheck the original field immediately before a write.
pub fn delivery_after_recheck(origin: FocusSnapshot, current: FocusSnapshot) -> Delivery {
    match current.target {
        TargetKind::Secure | TargetKind::Excluded => Delivery::Discard,
        TargetKind::Terminal | TargetKind::Selection | TargetKind::Unknown => Delivery::CopyOnly,
        TargetKind::Eligible => {
            let same_field = origin.window == current.window && origin.field == current.field;
            if same_field && origin.target == TargetKind::Eligible {
                Delivery::Insert
            } else {
                Delivery::CopyOnly
            }
        }
    }
}
