// SPDX-License-Identifier: GPL-3.0-only

//! Where the sound of the Mac goes. Wireless headphones change to the sound
//! of a telephone as soon as any program opens their microphone, and back
//! afterwards. The web view goes on playing through such a change without
//! anything to be heard, so the interface is told and starts its sound anew.

use std::ffi::c_void;
use std::time::Duration;

#[repr(C)]
struct Address {
    selector: u32,
    scope: u32,
    element: u32,
}

#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        object: u32,
        address: *const Address,
        qualifier_size: u32,
        qualifier: *const c_void,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
}

const SYSTEM: u32 = 1;
const DEFAULT_OUTPUT: u32 = u32::from_be_bytes(*b"dOut");
const SAMPLE_RATE: u32 = u32::from_be_bytes(*b"nsrt");

fn ask<T: Default>(object: u32, selector: u32) -> Option<T> {
    let address = Address {
        selector,
        scope: u32::from_be_bytes(*b"glob"),
        element: 0,
    };
    let mut value = T::default();
    let mut size = u32::try_from(size_of::<T>()).ok()?;
    // SAFETY: `value` has room for `size` bytes, and both properties asked
    // for below are plain numbers of exactly that size.
    let status = unsafe {
        AudioObjectGetPropertyData(
            object,
            &address,
            0,
            std::ptr::null(),
            &mut size,
            std::ptr::from_mut(&mut value).cast(),
        )
    };
    (status == 0).then_some(value)
}

/// The device that sounds go to, and how many samples a second it takes.
fn output() -> Option<(u32, u64)> {
    let device = ask::<u32>(SYSTEM, DEFAULT_OUTPUT).filter(|&device| device != 0)?;
    Some((device, ask::<f64>(device, SAMPLE_RATE)?.to_bits()))
}

/// Says each time when the sound goes another way than before. Never ends.
pub fn watch(changed: impl Fn()) {
    let mut known = output();
    loop {
        std::thread::sleep(Duration::from_secs(1));
        let now = output();
        if now.is_some() && now != known {
            changed();
            known = now;
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_output_of_this_mac_is_known_or_there_is_none() {
        if let Some((device, rate)) = super::output() {
            assert!(device > 0);
            assert!(f64::from_bits(rate) >= 8000.0);
        }
    }
}
