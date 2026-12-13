//! Exercise the SDK through Film's public sample and frame interfaces with an actual JPEG.
mod gop {
    mod tests {
        use kition_media_codecs::gop::{GopCache, VideoSamples};
        use kition_media_codecs::{Result, VideoDecoder, video::MjpegDecoder};
        use std::sync::atomic::{AtomicUsize, Ordering};
        use std::sync::{Arc, Mutex, mpsc};
        use std::time::Duration;

        #[derive(Clone, Copy, PartialEq)]
        enum FirstRead {
            Good,
            Corrupt,
            Panics,
            Worker,
        }

        struct Shot {
            bytes: Vec<u8>,
            reads: AtomicUsize,
            first: FirstRead,
            started: mpsc::Sender<()>,
            resume: Mutex<mpsc::Receiver<()>>,
            release: mpsc::Sender<()>,
        }

        impl VideoSamples for Shot {
            fn count(&self) -> usize {
                1
            }
            fn pts(&self, _: usize) -> i64 {
                0
            }
            fn sync_before(&self, _: usize) -> usize {
                0
            }
            fn sample_at(&self, _: i64) -> Option<usize> {
                // The first read stays in flight until a second request enters the cache.
                if self.first != FirstRead::Worker && self.reads.load(Ordering::SeqCst) == 1 {
                    self.release.send(()).unwrap();
                }
                Some(0)
            }
            fn make_decoder(&self) -> Result<Box<dyn VideoDecoder>> {
                Ok(Box::new(MjpegDecoder))
            }
            fn read(&self, _: usize) -> Result<Vec<u8>> {
                if self.reads.fetch_add(1, Ordering::SeqCst) == 0 {
                    self.started.send(()).unwrap();
                    self.resume.lock().unwrap().recv_timeout(Duration::from_secs(10)).expect("the second request progressed");
                    match self.first {
                        FirstRead::Corrupt => return Ok(Vec::new()),
                        FirstRead::Panics => panic!("injected read panic"),
                        _ => {}
                    }
                }
                Ok(self.bytes.clone())
            }
        }

        #[test]
        fn intra_frame_concurrent_monitor_and_export() {
            for first in [FirstRead::Good, FirstRead::Corrupt, FirstRead::Panics, FirstRead::Worker] {
                let mut bytes = Vec::new();
                image::codecs::jpeg::JpegEncoder::new(&mut bytes).encode(&[128; 12], 2, 2, image::ExtendedColorType::Rgb8).unwrap();
                let (started, ready) = mpsc::channel();
                let (release, resume) = mpsc::channel();
                let shot = Shot { bytes, reads: AtomicUsize::new(0), first, started, resume: Mutex::new(resume), release };
                let cache = GopCache::new(None);
                std::thread::scope(|scope| {
                    let monitor = scope.spawn(|| cache.frame(&shot, 0));
                    ready.recv_timeout(Duration::from_secs(10)).unwrap();
                    let export = if first == FirstRead::Worker {
                        let pool = rayon::ThreadPoolBuilder::new().num_threads(1).build().unwrap();
                        // A worker must complete independently before the monitor can continue.
                        let frame = pool.install(|| cache.frame(&shot, 0)).unwrap();
                        shot.release.send(()).unwrap();
                        frame
                    } else {
                        cache.frame(&shot, 0).unwrap()
                    };
                    let result = monitor.join();
                    match first {
                        FirstRead::Good => assert!(Arc::ptr_eq(&result.unwrap().unwrap(), &export)),
                        FirstRead::Corrupt => assert!(result.unwrap().is_err()),
                        FirstRead::Panics => assert!(result.is_err()),
                        FirstRead::Worker => assert!(result.unwrap().is_ok()),
                    }
                    if first != FirstRead::Worker {
                        assert!(Arc::ptr_eq(&cache.frame(&shot, 0).unwrap(), &export));
                    }
                    assert_eq!(shot.reads.load(Ordering::SeqCst), if first == FirstRead::Good { 1 } else { 2 });
                });
            }
        }
    }
}
