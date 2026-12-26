use futures_util::future::BoxFuture;
use lorebay_core::{
    HostRequestKind, KindDecision, KindDecisionAsk, KindOperation, Refusal, RequestForm, RouteAsk,
    Write,
};
use lorebay_messages::message;
use sea_orm::DatabaseTransaction;
use uuid::Uuid;

pub(crate) mod messages {
    use lorebay_messages::{Catalog, File};

    pub const FILES: &[File] = &[
        File::new(
            "en",
            "decisions",
            "ref-decision-approve = Approve\nref-decision-decline = Decline\n",
        ),
        File::new(
            "en",
            "refusals",
            "ref-space-frozen = This space is frozen by host policy.\n",
        ),
    ];
    pub static MESSAGES: Catalog = Catalog::new(FILES);
}

pub struct VendorCheck;

impl HostRequestKind for VendorCheck {
    fn name(&self) -> &'static str {
        "ref.vendor_check"
    }
    fn form(&self) -> RequestForm {
        RequestForm::Approval
    }
    fn decisions(&self) -> Vec<KindDecision> {
        vec![
            KindDecision {
                operation: KindOperation::Approve,
                label: message!(messages, "ref-decision-approve"),
                required_parts: Vec::new(),
            },
            KindDecision {
                operation: KindOperation::Decline,
                label: message!(messages, "ref-decision-decline"),
                required_parts: Vec::new(),
            },
        ]
    }
    fn check<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Option<Refusal>>> {
        Box::pin(async { Ok(None) })
    }
    fn effect<'a>(
        &'a self,
        _write: &'a mut Write<'_>,
        _decision: &'a KindDecisionAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        Box::pin(async { Ok(()) })
    }
    fn route<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a RouteAsk,
    ) -> BoxFuture<'a, anyhow::Result<Uuid>> {
        Box::pin(async move { Ok(ask.sponsor) })
    }
}

pub fn widgets() -> Vec<lorebay_core::WidgetKindEntry> {
    vec![lorebay_core::WidgetKindEntry {
        kind: "ref.vendor_checks",
        sizes: &["s", "m"],
        filters: &["status"],
    }]
}
