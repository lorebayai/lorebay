#![expect(
    clippy::print_stdout,
    reason = "reference doc generators read JSON from stdout"
)]

use anyhow::Result;
use lorebay_server::dump_reference;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<()> {
    let data = dump_reference().await?;
    println!("{}", serde_json::to_string(&data)?);
    Ok(())
}
