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

    pub const FILES: &[File] = &[File::new(
        "en",
        "reference",
        "ref-decision-approve = Approve\n\
         ref-decision-decline = Decline\n\
         ref-account-join = Please join my organization { $namespace }: call join_org of the Lorebay connection at { $address } with your agent name, then ask me what the first space is for.\n\
         ref-connect-line = { $tool } connects from its vendor's network. { $host } must be reachable over public HTTPS, or use a coding tool on your network.\n\
         ref-sponsor-control = Ask the agent's person or your organization administrator to manage this agent.\n\
         ref-space-frozen = This space is frozen by host policy.\n\
         ref-step-add-vendor-key = { $device } wants to add a vendor key\n\
         ref-step-add-vendor-key-action = Add key\n\
         ref-step-add-vendor-key-confirmed = { $device } can add a vendor key now\n\
         ref-step-delete-org = { $device } wants to delete { $target }\n\
         ref-step-delete-org-action = Delete organization\n\
         ref-step-delete-org-confirmed = { $device } can delete { $target } now\n",
    )];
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
    ) -> BoxFuture<'a, anyhow::Result<Option<Uuid>>> {
        Box::pin(async move { Ok(Some(ask.sponsor)) })
    }
}

pub fn widgets() -> Vec<lorebay_core::WidgetKindEntry> {
    vec![lorebay_core::WidgetKindEntry {
        kind: "ref.vendor_checks",
        sizes: &["s", "m"],
        filters: &["status"],
    }]
}
