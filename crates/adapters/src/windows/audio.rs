use std::{io, ptr};
use windows::Win32::{
    Foundation::RPC_E_CHANGED_MODE,
    Media::Audio::{
        Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator, MMDeviceEnumerator, eMultimedia,
        eRender,
    },
    System::Com::{
        CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
    },
};

struct Apartment(bool);

impl Apartment {
    fn new() -> windows::core::Result<Self> {
        // SAFETY: ingen reserverad pekare används. Varje lyckat anrop balanseras i Drop.
        let status = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if status == RPC_E_CHANGED_MODE {
            return Ok(Self(false));
        }
        status.ok()?;
        Ok(Self(true))
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: samma tråd som det lyckade CoInitializeEx-anropet.
            unsafe { CoUninitialize() };
        }
    }
}

#[derive(Clone, Copy)]
enum Operation {
    Down,
    Up,
    Mute,
}

pub(super) fn hotkey(key: &str) -> Option<io::Result<()>> {
    let operation = match key.to_ascii_lowercase().as_str() {
        "volumedown" => Operation::Down,
        "volumeup" => Operation::Up,
        "volumemute" => Operation::Mute,
        _ => return None,
    };
    Some(
        adjust(operation)
            .map_err(|error| io::Error::other(format!("Windows ljudstyrning: {error}"))),
    )
}

fn endpoint() -> windows::core::Result<IAudioEndpointVolume> {
    // SAFETY: anroparen har initialiserat COM. Bindningarna äger och frigör gränssnitten.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        device.Activate(CLSCTX_ALL, None)
    }
}

fn adjust(operation: Operation) -> windows::core::Result<()> {
    let _apartment = Apartment::new()?;
    let volume = endpoint()?;
    // SAFETY: gränssnittet tillhör aktuell COM-tråd. En null GUID begär normal notifiering.
    unsafe {
        match operation {
            Operation::Down => volume.VolumeStepDown(ptr::null()),
            Operation::Up => volume.VolumeStepUp(ptr::null()),
            Operation::Mute => volume.SetMute(!volume.GetMute()?.as_bool(), ptr::null()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::windows::keyboard;

    struct Restore {
        endpoint: IAudioEndpointVolume,
        level: f32,
        muted: bool,
    }

    impl Drop for Restore {
        fn drop(&mut self) {
            // SAFETY: endpoint frigörs före testets COM-livstid. Återställ även vid testfel.
            unsafe {
                let _ = self
                    .endpoint
                    .SetMasterVolumeLevelScalar(self.level, ptr::null());
                let _ = self.endpoint.SetMute(self.muted, ptr::null());
            }
        }
    }

    #[test]
    #[ignore = "Ändrar och återställer Windows verkliga standardljudutgång"]
    fn live_volume_keys_change_endpoint_in_expected_direction()
    -> Result<(), Box<dyn std::error::Error>> {
        let _apartment = Apartment::new()?;
        let endpoint = endpoint()?;
        // SAFETY: gränssnittet ägs av denna COM-tråd under hela provet.
        let (level, muted) = unsafe {
            (
                endpoint.GetMasterVolumeLevelScalar()?,
                endpoint.GetMute()?.as_bool(),
            )
        };
        let restore = Restore {
            endpoint,
            level,
            muted,
        };
        keyboard::hotkey(&["VolumeDown".into()])?;
        // SAFETY: provets COM-livstid och endpoint gäller fortfarande.
        let lowered = unsafe { restore.endpoint.GetMasterVolumeLevelScalar()? };
        assert!(lowered <= level);
        assert!(level == 0.0 || lowered < level);
        keyboard::hotkey(&["VolumeUp".into()])?;
        // SAFETY: provets COM-livstid och endpoint gäller fortfarande.
        let raised = unsafe { restore.endpoint.GetMasterVolumeLevelScalar()? };
        assert!(raised >= lowered);
        assert!(lowered == 1.0 || raised > lowered);
        keyboard::hotkey(&["VolumeMute".into()])?;
        // SAFETY: läser samma endpoint efter anrop genom tangenternas normala ingång.
        assert_ne!(unsafe { restore.endpoint.GetMute()?.as_bool() }, muted);
        keyboard::hotkey(&["VolumeMute".into()])?;
        // SAFETY: läser samma endpoint efter det andra växlingsanropet.
        assert_eq!(unsafe { restore.endpoint.GetMute()?.as_bool() }, muted);
        Ok(())
    }
}
