#[derive(Clone, Copy, Debug)]
pub enum FileOperation<'a> {
    Download(&'a str),
    Upload,
}
