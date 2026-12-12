//! Shell extraction, scaling and PNG compression are blocking, so do them off the input thread.
use crate::*;
use std::cell::RefCell;

#[derive(Default)]
struct Cache {
    requests: Option<mpsc::Sender<(String, u32)>>,
    entries: HashMap<String, Entry>,
    generation: u64,
}
struct Entry {
    requested: u32,
    data: String,
}
thread_local! {static CACHE:RefCell<Cache>=RefCell::new(Cache::default());}
pub fn start(events: Sender) {
    let (tx, rx) = mpsc::channel::<(String, u32)>();
    CACHE.with(|c| c.borrow_mut().requests = Some(tx));
    std::thread::spawn(move || {
        use windows::Win32::System::Com::{
            CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED,
        };
        let initialized = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };
        while let Ok(first) = rx.recv() {
            let start = Instant::now();
            let mut results = Vec::new();
            let mut request = first;
            loop {
                let (path, size) = request;
                let data = platform::icon(&path, size)
                    .map(|bytes| webview::png_url(&bytes, size))
                    .unwrap_or_default();
                results.push((path, size, data));
                if start.elapsed() >= Duration::from_millis(48) || results.len() == 8 {
                    break;
                }
                match rx.try_recv() {
                    Ok(next) => request = next,
                    Err(_) => break,
                }
            }
            events.send(Event::Icons(results));
        }
        if initialized {
            unsafe { CoUninitialize() }
        }
    });
}
pub fn generation() -> u64 {
    CACHE.with(|v| v.borrow().generation)
}
pub fn url(path: &str, size: u32) -> String {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(e) = c.entries.get(path) {
            if e.requested >= size {
                return e.data.clone();
            }
        }
        let Some(tx) = &c.requests else {
            return String::new();
        };
        if tx.send((path.to_owned(), size)).is_err() {
            return String::new();
        }
        if c.entries.len() >= 96 && !c.entries.contains_key(path) {
            c.entries.clear()
        }
        let e = c.entries.entry(path.to_owned()).or_insert_with(|| Entry {
            requested: size,
            data: String::new(),
        });
        e.requested = size;
        e.data.clone()
    })
}
pub fn install(images: Vec<(String, u32, String)>) -> bool {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        let mut changed = false;
        for (path, size, data) in images {
            if let Some(entry) = c.entries.get_mut(&path) {
                if entry.requested == size && !data.is_empty() && data != entry.data {
                    entry.data = data;
                    changed = true
                }
            }
        }
        if changed {
            c.generation += 1
        }
        changed
    })
}
