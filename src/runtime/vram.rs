//! Per-process DXGI LOCAL usage, separate from logical asset sizes.
#[derive(Default)]
pub struct Meter {
    #[cfg(windows)]
    adapter: Option<windows::Win32::Graphics::Dxgi::IDXGIAdapter3>,
    pub samples: Vec<[u64; 2]>,
}
impl Meter {
    #[cfg(windows)]
    pub fn init(&mut self, name: &str) {
        use windows::{core::Interface, Win32::Graphics::Dxgi::*};
        // Only use a unique matching adapter. Do not silently report another GPU.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return;
            };
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(d) = adapter.GetDesc1() else { continue };
                let n = d
                    .Description
                    .iter()
                    .position(|&v| v == 0)
                    .unwrap_or(d.Description.len());
                if String::from_utf16_lossy(&d.Description[..n]) == name {
                    if self.adapter.is_some() {
                        self.adapter = None;
                        return;
                    }
                    self.adapter = adapter.cast().ok();
                }
            }
        }
    }
    #[cfg(not(windows))]
    pub fn init(&mut self, _: &str) {}
    pub fn sample(&self) -> Option<[u64; 2]> {
        #[cfg(windows)]
        {
            use windows::Win32::Graphics::Dxgi::*;
            let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            // The COM interface outlives the call; info is writable stack storage.
            unsafe {
                self.adapter
                    .as_ref()?
                    .QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info)
                    .ok()?;
            }
            Some([info.CurrentUsage, info.Budget])
        }
        #[cfg(not(windows))]
        None
    }
}
