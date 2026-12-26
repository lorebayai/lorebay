use lorebay_core::RequestRead;

pub(crate) trait RequestReadExt<T> {
    fn expect_full(&self) -> &T;
}

impl<T> RequestReadExt<T> for RequestRead<T> {
    #[expect(
        clippy::panic,
        reason = "A compact answer fails this ordinary-caller assertion"
    )]
    fn expect_full(&self) -> &T {
        match self {
            Self::Full(value) => value,
            Self::Waiting { .. } => panic!("Expected the ordinary caller's full request"),
        }
    }
}
