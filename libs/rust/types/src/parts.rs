use std::any::{Any, TypeId};
use std::collections::HashMap;

/// Values keyed by their type, at most one per type.
#[derive(Debug, Default)]
pub struct Parts {
    values: HashMap<TypeId, Box<dyn Any + Send + Sync>>,
}

impl Parts {
    /// Returns a clone of the stored `T`, or `None` when none was inserted.
    pub fn get<T: Clone + 'static>(&self) -> Option<T> {
        self.values
            .get(&TypeId::of::<T>())
            .and_then(|value| value.downcast_ref::<T>())
            .cloned()
    }

    /// Stores `value`, replacing any earlier `T`.
    pub fn insert<T: Send + Sync + 'static>(&mut self, value: T) {
        self.values.insert(TypeId::of::<T>(), Box::new(value));
    }
}
