/// Names a part of the product that release gates turn on or off.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct Surface(pub &'static str);
