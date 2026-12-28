use anyhow::Result;

use crate::helpers::image_output;

#[tokio::test]
async fn renderer_image_contains_third_party_notices() -> Result<()> {
    image_output(
        "test -s /usr/share/doc/pdfium/LICENSE && test -s /usr/share/doc/pdfium/licenses/abseil.txt && grep -q 'axum' /usr/share/doc/lorebay-renderer/THIRD-PARTY-NOTICES.txt",
        b"",
    )
    .await?;
    Ok(())
}
