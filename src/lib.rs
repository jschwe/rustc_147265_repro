/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

use std::fmt::Display;
use serde::de::VariantAccess;
use serde::{Deserialize, Deserializer, Serialize, Serializer};


/// A GenericSender that sends messages to a [GenericReceiver].
///
/// The sender supports sending messages cross-process, if servo is run in multiprocess mode.
#[derive(Serialize, Deserialize)]
pub struct GenericSender<T: Serialize>(GenericSenderVariants<T>);

/// The actual GenericSender variant.
///
/// This enum is private, so that outside code can't construct a GenericSender itself.
/// This ensures that users can't construct a crossbeam variant in multiprocess mode.
#[derive(Serialize, Deserialize)]
enum GenericSenderVariants<T: Serialize> {
    Ipc(ipc_channel::ipc::IpcSender<T>),
    #[serde(with = "serde_crossbeam_sender")]
    Crossbeam(crossbeam_channel::Sender<Result<T, ipc_channel::Error>>),
}

mod serde_crossbeam_sender {
    use std::hint::black_box;
    use std::ptr;

    use serde::de::{Error, Unexpected, VariantAccess};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    type CrossbeamResultSender<T> = crossbeam_channel::Sender<Result<T, ipc_channel::Error>>;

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
        T: Serialize + Deserialize<'de>,
    {
        let addr: usize = u64::deserialize(d)?.try_into().unwrap();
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
            GenericSenderVariants::Ipc(ref chan) => {
                GenericSender(GenericSenderVariants::Ipc(chan.clone()))
            },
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
            GenericSenderVariants::Ipc(sender) => sender
                .send(msg)
                .map_err(|e| ()),
            GenericSenderVariants::Crossbeam(sender) => {
                sender.send(Ok(msg)).map_err(|_| ())
            },
        }
    }
}



/// Private helper function to create a crossbeam based channel.
///
/// Do NOT make this function public!
fn new_generic_channel_crossbeam<T>() -> (GenericSender<T>, crossbeam_channel::Receiver<Result<T, ipc_channel::Error>>)
where
    T: Serialize + for<'de> serde::Deserialize<'de>,
{
    let (tx, rx) = crossbeam_channel::unbounded();
    (
        GenericSender(GenericSenderVariants::Crossbeam(tx)),
        rx,
    )
}

#[cfg(test)]
mod single_process_channel_tests {
    use bincode::Options;

    use crate::{
        GenericSender, new_generic_channel_crossbeam,
    };

    #[test]
    fn serialize_roundtrip_bincode() {
        let (generic_sender, generic_receiver) = new_generic_channel_crossbeam::<u64>();
        let mut data = Vec::with_capacity(1024);
        // let opts = bincode::options()
        //     .with_varint_encoding()
        //     .reject_trailing_bytes();
        // opts.serialize_into(&mut data, &generic_sender)
        //     .expect("Serialization failed");
        bincode::serialize_into(&mut data, &generic_sender).expect("Serialization failed");
        eprintln!("Serialized: {data:?}",);
        // let reconstructed: GenericSender<u64> =
        //     opts.deserialize(&data).expect("Deserialization failed");
        let reconstructed: GenericSender<u64> =
            bincode::deserialize(&data).expect("Deserialization failed");
        reconstructed.send(42).unwrap();
        let num = generic_receiver.recv().unwrap().unwrap();
        assert_eq!(num, 42);
    }
}