use std::fmt::Debug;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lorebay_server::Server;
use lorebay_storage::BlobStoreKind;
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};

use crate::helpers::Fixture;

#[tokio::test]
async fn server_opens_the_blob_store_from_config() {
    let fixture = Fixture::new().await;
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    let blobs = fixture.directory.path().join("blobs");
    assert!(blobs.is_dir());
    assert_eq!(
        fs::metadata(&blobs).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(blobs.join("lorebay/.writes").is_dir());
    drop(router);
    fixture.close().await;

    let mut fixture = Fixture::new().await;
    let path = fixture.directory.path().join("a-file");
    fs::write(&path, b"occupied").unwrap();
    fixture.config.storage.path = Some(path.clone());
    let error = Server::builder(fixture.config.clone())
        .build()
        .await
        .err()
        .unwrap();
    let message = format!("{error:#}");
    assert!(message.contains("storage.path"), "{message}");
    assert!(message.contains(&path.display().to_string()), "{message}");
    fixture.close().await;

    let mut fixture = Fixture::new().await;
    fixture.config.storage.blob_store = BlobStoreKind::S3;
    fixture.config.storage.s3.region = Some("us-east-1".to_owned());
    let errors = Arc::new(AtomicUsize::new(0));
    let layer = MissingBucket(errors.clone());
    let router = Server::builder(fixture.config.clone())
        .build()
        .with_subscriber(tracing_subscriber::registry().with(layer))
        .await
        .unwrap();
    assert_eq!(errors.load(Ordering::SeqCst), 1);
    assert!(!fixture.directory.path().join("blobs").exists());
    drop(router);
    fixture.close().await;
}

struct MissingBucket(Arc<AtomicUsize>);

struct Message(bool);

impl<S: Subscriber> Layer<S> for MissingBucket {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            let mut message = Message(false);
            event.record(&mut message);
            if message.0 {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message"
            && format!("{value:?}").contains("`storage.s3.bucket` is not set")
        {
            self.0 = true;
        }
    }
}
