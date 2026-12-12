use anyhow::{Result, ensure};
use typed_builder::TypedBuilder;

use super::Ledger;

/// HTTP/MCP proofs are executed here. Library-only proofs belong to the owning
/// API suite and are identified separately, never counted as daemon executions.
#[derive(Clone, Copy, Debug)]
pub enum WriteDriver {
    Case(&'static str),
    Http(&'static str, &'static str),
    Library(&'static str),
    Tool(&'static str),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WriteResult {
    pub operation: &'static str,
    pub evidence: WriteEvidence,
}

#[derive(Clone, Debug)]
pub enum WriteEvidence {
    Executed(String),
    OwningSuite(&'static str),
}

impl WriteDriver {
    pub fn result(self, operation: &'static str, ledger: &Ledger) -> Result<WriteResult> {
        let key = match self {
            Self::Case(name) => format!("case {name}"),
            Self::Http(method, path) => format!("{method} {path}"),
            Self::Tool(name) => format!("tool {name}"),
            Self::Library(suite) => {
                return Ok(WriteResult::builder()
                    .operation(operation)
                    .evidence(WriteEvidence::OwningSuite(suite))
                    .build());
            }
        };
        ensure!(
            ledger.contains(&key),
            "unexecuted {operation} driver: {key}"
        );
        Ok(WriteResult::builder()
            .operation(operation)
            .evidence(WriteEvidence::Executed(key))
            .build())
    }
}

// One declaration emits both the exhaustive match and the runnable cases.
// A missing variant fails compilation; a skipped driver fails its result check.
#[doc(hidden)]
#[macro_export]
macro_rules! __isolation_write_cases {
    ($($operation:ident => $driver:expr),+ $(,)?) => {
        fn write_operation_results(ledger: &$crate::IsolationLedger)
        -> ::anyhow::Result<::std::vec::Vec<$crate::IsolationWriteResult>> {
            fn driver(operation: ::lorebay_core::WriteOperation) -> $crate::IsolationWriteDriver {
                match operation {
                    $(::lorebay_core::WriteOperation::$operation => $driver),+
                }
            }
            [$( (stringify!($operation), ::lorebay_core::WriteOperation::$operation) ),+]
                .into_iter().map(|(name, operation)| driver(operation).result(name, ledger)).collect()
        }
    };
}
