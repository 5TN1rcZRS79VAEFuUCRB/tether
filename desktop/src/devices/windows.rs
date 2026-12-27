//! What only Windows itself says about microphones and speakers.

use std::ptr;

use windows::{
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Foundation::PROPERTYKEY,
        Media::Audio::{
            DEVICE_STATE_ACTIVE, EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
            PKEY_AudioEngine_DeviceFormat, WAVEFORMATEX, eCapture, eConsole, eRender,
        },
        System::{
            Com::{
                CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, STGM_READ,
                StructuredStorage::PROPVARIANT,
            },
            Variant::VT_BLOB,
        },
    },
    core::{BSTR, Result},
};

#[derive(Debug, Clone)]
pub struct Device {
    pub name: String,
    /// How many samples a second Windows has it run at.
    pub rate: Option<u32>,
}

/// The microphones that are plugged in and switched on.
pub fn microphones() -> Vec<Device> {
    all(eCapture)
}

/// And the speakers.
pub fn speakers() -> Vec<Device> {
    all(eRender)
}

/// The name of the everyday default one, not of the one "for communications".
pub fn default_microphone() -> Option<String> {
    default(eCapture)
}

/// And of the speakers.
pub fn default_speakers() -> Option<String> {
    default(eRender)
}

fn default(flow: EDataFlow) -> Option<String> {
    let _com = Com::new();
    // SAFETY: COM runs on this thread, here and wherever this is asked below.
    unsafe { enumerator().ok()?.GetDefaultAudioEndpoint(flow, eConsole) }.ok().and_then(|device| name(&device))
}

fn all(flow: EDataFlow) -> Vec<Device> {
    let _com = Com::new();
    let list = || -> Result<Vec<Device>> {
        // SAFETY: as above.
        unsafe {
            let devices = enumerator()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
            Ok((0..devices.GetCount()?)
                .filter_map(|index| {
                    let device = devices.Item(index).ok()?;
                    Some(Device { name: name(&device)?, rate: rate(&device) })
                })
                .collect())
        }
    };
    list().inspect_err(|error| tracing::warn!("Windows' sound devices: {error}")).unwrap_or_default()
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    // SAFETY: as above.
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

fn name(device: &IMMDevice) -> Option<String> {
    Some(BSTR::try_from(&property(device, &PKEY_Device_FriendlyName)?).ok()?.to_string())
}

fn rate(device: &IMMDevice) -> Option<u32> {
    let value = property(device, &PKEY_AudioEngine_DeviceFormat)?;
    if value.vt() != VT_BLOB {
        return None;
    }
    // SAFETY: that's what it is, so it points to so many bytes, whether or not
    // a format may start there.
    unsafe {
        let blob = value.Anonymous.Anonymous.Anonymous.blob;
        (blob.cbSize as usize >= size_of::<WAVEFORMATEX>())
            .then(|| ptr::read_unaligned(blob.pBlobData.cast::<WAVEFORMATEX>()).nSamplesPerSec)
    }
}

fn property(device: &IMMDevice, key: &PROPERTYKEY) -> Option<PROPVARIANT> {
    // SAFETY: as above.
    unsafe { device.OpenPropertyStore(STGM_READ).ok()?.GetValue(key).ok() }
}

/// COM, on this thread for as long as it's kept. One that has it goes on so.
struct Com(bool);

impl Com {
    fn new() -> Self {
        // SAFETY: undone on the same thread, unless it wasn't this that did it.
        Self(unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: made before anything that needs it, it goes after that.
            unsafe { CoUninitialize() };
        }
    }
}
