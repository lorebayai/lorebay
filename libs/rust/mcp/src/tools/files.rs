use futures_util::{StreamExt, stream};
use lorebay_core::{
    Caller, FileAt, FileStreams, LibraryState, StorePart, StoreReport, put_agent_file_part,
    report_agent_file, start_agent_file_store,
};
use serde_json::Value;

use super::{Arguments, ToolError, target, value};

pub(super) async fn upload(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    arguments: &Arguments,
) -> Result<Value, ToolError> {
    if let Some((store, sent)) = arguments.store_report()? {
        let report = StoreReport {
            at: None,
            store: &store,
            sent,
        };
        return value(report_agent_file(state, streams, caller, report).await?);
    }
    let input = arguments.new_file()?;
    let content = arguments.inline_content(input.size)?;
    let task_id = arguments.string("task_id")?;
    let store = state
        .run_write(async |write| {
            start_agent_file_store(write, streams, caller, target(&task_id), input).await
        })
        .await?;
    let Some(content) = content else {
        return value(store);
    };
    let at = FileAt {
        space: &store.space_id,
        file: &store.id,
    };
    let part = StorePart {
        at: at.clone(),
        store: &store.id,
        offset: 0,
    };
    let bytes = stream::iter([Ok(content.into())]).boxed();
    put_agent_file_part(state, streams, caller, part, bytes).await?;
    let report = StoreReport {
        at: Some(at),
        store: &store.id,
        sent: store.declared_size,
    };
    value(report_agent_file(state, streams, caller, report).await?)
}
