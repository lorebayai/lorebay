use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::job::SandboxJob;
use crate::{Facts, FileKind, RenditionKind, archive, media, page, pdf};

#[derive(Debug, Error)]
pub(crate) enum ConvertError {
    #[error("{0}")]
    Failed(String),
    #[error("the file is password protected")]
    PasswordProtected,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct Converted {
    pub(crate) pack: Vec<u8>,
    pub(crate) facts: Facts,
}

pub(crate) fn convert(job: &SandboxJob, source: &[u8]) -> Result<Converted, ConvertError> {
    let converted = match (job.file_kind, job.rendition_kind) {
        (FileKind::Archive, RenditionKind::Listing) => {
            archive::listing(source, job.extension.as_deref())
        }
        (FileKind::Audio | FileKind::Video, RenditionKind::Playable) => {
            media::playable(source, job)
        }
        (FileKind::Video, RenditionKind::Sprite) => media::sprite(source, job),
        (FileKind::Video, RenditionKind::Still) => media::still(source, job),
        (FileKind::Page, RenditionKind::Scriptless) => page::scriptless(source),
        (FileKind::Page, RenditionKind::Still) => page::still(source),
        (FileKind::Pdf, RenditionKind::Still) => pdf::still(source),
        (FileKind::Pdf, RenditionKind::Pages) => pdf::pages(source, job.bound),
        (kind, rendition) => Err(ConvertError::Failed(format!(
            "{kind:?} takes no {rendition:?} rendition"
        ))),
    }?;
    let length = u64::try_from(converted.pack.len()).map_err(failed)?;
    if length > job.bound {
        return Err(ConvertError::Failed(format!(
            "the rendition's {length} bytes pass its bound of {}",
            job.bound
        )));
    }
    Ok(converted)
}

pub(crate) fn failed(error: impl ToString) -> ConvertError {
    ConvertError::Failed(error.to_string())
}
