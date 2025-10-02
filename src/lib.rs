/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */
use std::{fmt, ptr};
use std::hint::black_box;
use std::marker::PhantomData;
use std::sync::Arc;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde::de::Error;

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

impl<T> Serialize for MySender<T>
where T: Serialize
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer
    {
        // We know everything is in one address-space, so we can "serialize" the sender by
        // sending a leaked Box pointer.
        let leaked_sender = Box::into_raw(Box::new(self.clone()));
        let sender_clone_addr: usize = leaked_sender.expose_provenance();
        println!("Serialized addr is {:X}", sender_clone_addr);
        serializer.serialize_newtype_struct("MySender", &sender_clone_addr)
    }
}

struct MySenderVisitor<T> {
    marker: PhantomData<T>,
}

impl<'de, T: Serialize + Deserialize<'de>> serde::de::Visitor<'de> for MySenderVisitor<T> {
    type Value = MySender<T>;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a MySender")
    }

    fn visit_newtype_struct<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_u64(self)
    }

    fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E>
    where
        E: Error,
    {
        let addr = v as usize;
        let ptr: *mut Self::Value = ptr::with_exposed_provenance_mut(addr);
        assert!(!ptr.is_null());
        let reconstructed = unsafe { Box::from_raw(ptr) };
        Ok(*reconstructed)
    }
}

impl<'a, T: Serialize + Deserialize<'a>> Deserialize<'a> for MySender<T> {
    fn deserialize<D>(d: D) -> Result<MySender<T>, D::Error>
    where
        D: Deserializer<'a>,
    {
        d.deserialize_newtype_struct("MySender", MySenderVisitor { marker: PhantomData })
    }
}

#[cfg(test)]
mod single_process_channel_tests {
    use std::sync::Arc;

    use crate::MySender;

    #[test]
    fn serialize_roundtrip_bincode() {
        let generic_sender: MySender<u64> = MySender {
           inner: Arc::new(42_u64),
        };
        let mut data = Vec::with_capacity(1024);
        bincode::serialize_into(&mut data, &generic_sender).expect("Serialization failed");
        eprintln!("Serialized: {data:?}",);

        let reconstructed: MySender<u64> =
            bincode::deserialize(&data).expect("Deserialization failed");

        reconstructed.send(42_u64).unwrap();
    }

    // #[test]
    // fn serialize_roundtrip_bincode2() {
    //     let generic_sender = MySender {
    //         inner: Arc::new(42),
    //     };
    //     let generic_sender = GenericSenderVariants::Crossbeam(generic_sender);
    //     let config = bincode::config::standard().with_fixed_int_encoding();
    //     let data = bincode::serde::encode_to_vec(&generic_sender, config.clone()).unwrap();
    //     eprintln!("Serialized: {data:?} - len: {}", data.len());
    //
    //     let (reconstructed, _len): (GenericSender<u64>, _) = bincode::serde::decode_from_slice(&data, config).unwrap();
    //     reconstructed.send(42).unwrap();
    // }
}