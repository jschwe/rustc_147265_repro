/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::fmt::Display;
use std::hint::black_box;
use std::sync::Arc;
use serde::de::VariantAccess;
use serde::{Deserialize, Deserializer, Serialize, Serializer};


/// A GenericSender that sends messages to a [GenericReceiver].
///
/// The sender supports sending messages cross-process, if servo is run in multiprocess mode.
#[derive(Serialize, Deserialize)]
pub struct GenericSender<T: Serialize>(GenericSenderVariants<T>);

struct MySender<T> {
    inner: Arc<T>,
}

impl<T> Clone for MySender<T> {
    fn clone(&self) -> Self {
        Self {
            inner: self.inner.clone(),
        }
    }
}

impl<T> MySender<T> {
    fn send(&self, value: T) -> Result<(), ()> {
        println!("Sending ....");
        black_box(value);
        Ok(())
    }
}

/// The actual GenericSender variant.
///
/// This enum is private, so that outside code can't construct a GenericSender itself.
/// This ensures that users can't construct a crossbeam variant in multiprocess mode.
#[derive(Serialize, Deserialize)]
enum GenericSenderVariants<T: Serialize> {
    #[serde(with = "serde_crossbeam_sender")]
    Crossbeam(MySender<T>),
}

mod serde_crossbeam_sender {
    use std::hint::black_box;
    use std::ptr;

    use serde::de::{Error, Unexpected, VariantAccess};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use crate::MySender;

    type CrossbeamResultSender<T> = MySender<T>;

    pub fn serialize<S, T>(sender: &CrossbeamResultSender<T>, s: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
        T: Serialize,
    {
        // We know everything is in one address-space, so we can "serialize" the sender by
        // sending a leaked Box pointer.
        let leaked_sender = Box::into_raw(Box::new(sender.clone()));
        let sender_clone_addr: usize = leaked_sender.expose_provenance();
        println!("Serialized addr is {:X}", sender_clone_addr);
        s.serialize_u64(sender_clone_addr as u64)
    }

    pub fn deserialize<'de, D, T>(d: D) -> Result<CrossbeamResultSender<T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Serialize
    {
        let addr: usize = u64::deserialize(d)?.try_into().unwrap();
        // let addr = black_box(addr);
        // println!("Deserialized addr is {:X}", addr);
        let align = addr % align_of::<T>();
        if addr == 0 {
            return Err(D::Error::invalid_value(
                Unexpected::Unsigned(addr as u64),
                &"Null pointer",
            ));
        } else if align != 0 {
            eprintln!(
                "{addr:x} - should be aligned to {} - expr: {}",
                align_of::<T>(),
                align
            );
            return Err(D::Error::invalid_value(
                Unexpected::Unsigned(addr as u64),
                &"addr was not aligned correctly to the expected type",
            ));
        }
        assert_eq!(
            addr % align_of::<T>(),
            0,
            "{addr:X} is not aligned to {}",
            align_of::<T>()
        );
        assert_ne!(addr, 0);
        let ptr: *mut CrossbeamResultSender<T> = ptr::with_exposed_provenance_mut(addr);
        assert!(!ptr.is_null());
        assert!(ptr.is_aligned());
        // SAFETY: We know we are in the same address space as the sender, so we can safely
        // reconstruct the Box.
        #[allow(unsafe_code)]
        let sender = unsafe { Box::from_raw(ptr) };
        Ok(*sender)
    }
}

impl<T> Clone for GenericSender<T>
where
    T: Serialize,
{
    fn clone(&self) -> Self {
        match self.0 {
            GenericSenderVariants::Crossbeam(ref chan) => {
                GenericSender(GenericSenderVariants::Crossbeam(chan.clone()))
            },
        }
    }
}

impl<T: Serialize> GenericSender<T> {
    #[inline]
    pub fn send(&self, msg: T) -> Result<(), ()> {
        match &self.0 {
            GenericSenderVariants::Crossbeam(sender) => {
                sender.send(msg)
            },
        }
    }
}

#[cfg(test)]
mod single_process_channel_tests {
    use std::sync::Arc;
    use bincode::Options;

    use crate::{GenericSender, GenericSenderVariants, MySender};

    #[test]
    fn serialize_roundtrip_bincode() {
        let generic_sender = MySender {
           inner: Arc::new(42),
        };
        let generic_sender = GenericSenderVariants::Crossbeam(generic_sender);
        let mut data = Vec::with_capacity(1024);
        bincode::serialize_into(&mut data, &generic_sender).expect("Serialization failed");
        eprintln!("Serialized: {data:?}",);

        let reconstructed: GenericSender<u64> =
            bincode::deserialize(&data).expect("Deserialization failed");
        reconstructed.send(42).unwrap();
    }
}