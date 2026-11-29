//! Every section of the demo. The chunking check needs no network. Each section over the wire gets its own server and
//! upload folder, so the sections can run side by side.

use multipart_forms_uploads::checks::{self, World};

#[test]
fn the_parser_does_not_care_how_the_body_is_cut() {
    checks::chunking_invariant();
}

macro_rules! section {
    ($($name:ident),* $(,)?) => {
        $(
            #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
            async fn $name() {
                let w = World::start().await;
                checks::$name(&w).await;
                w.stop().await;
            }
        )*
    };
}

section!(
    urlencoded_forms,
    multipart_upload,
    streaming_upload,
    size_limit,
    hostile_filenames,
    sniffing,
    malformed_multipart,
);
