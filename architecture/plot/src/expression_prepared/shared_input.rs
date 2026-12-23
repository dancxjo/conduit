//! One immutable input schema shared by all prepared expression children.
#[cfg(target_has_atomic = "ptr")]
pub(super) type Shared<T> = alloc::sync::Arc<T>;
#[cfg(not(target_has_atomic = "ptr"))]
pub(super) type Shared<T> = alloc::rc::Rc<T>;

pub(super) type SharedBytes = Shared<[u8]>;
pub(super) type SharedSchema = Shared<conduit_core::PreparedStructuredValueValidator>;
