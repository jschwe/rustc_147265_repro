/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */
use serde::de::Error;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::hint::black_box;
use std::marker::PhantomData;
use std::sync::Arc;
use std::{fmt, ptr};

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

impl<T> MySender<T>
where
    T: Serialize,
{
    fn send(&self, value: T) -> Result<(), ()> {
        black_box(value);
        Ok(())
    }
}

impl<T> Serialize for MySender<T>
where
    T: Serialize,
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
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

    // ---------
    // Variant 2: deserialize usize: Testcase passes
    // ---------

    fn visit_newtype_struct<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        // Newtype structs transparently serialize to the inner type.
        let addr = usize::deserialize(deserializer)?;
        let is_aligned = addr % align_of::<Self::Value>() == 0;
        // Adding these checks here, adds branches, which causes the UB to manifest more
        // visibly. We can also remove / comment the checks here, and the Box::from_raw will fail.
        if addr == 0 {
            return Err(D::Error::custom("address is zero"));
        } else if !is_aligned {
            // Result: "addr 103791B10 is not aligned to 8. is_aligned: true"
            // The above line is only possible if we have UB (and the condition check is optimized away).
            let msg = format!(
                "addr {addr:X} is not aligned to {}. is_aligned: {is_aligned}",
                align_of::<Self::Value>()
            );
            return Err(D::Error::custom(msg));
        }
        let ptr: *mut Self::Value = ptr::with_exposed_provenance_mut(addr);
        assert!(!ptr.is_null());
        let reconstructed = unsafe { Box::from_raw(ptr) };
        Ok(*reconstructed)
    }

    // ---------
    // Variant 2: deserialize u64 and cast to usize: Testcase passes
    // ---------

    // fn visit_newtype_struct<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    // where
    //     D: Deserializer<'de>,
    // {
    //     deserializer.deserialize_u64(self)
    // }
    //
    // fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E>
    // where
    //     E: Error,
    // {
    //     let addr = v as usize;
    //     let ptr: *mut Self::Value = ptr::with_exposed_provenance_mut(addr);
    //     assert!(!ptr.is_null());
    //     let reconstructed = unsafe { Box::from_raw(ptr) };
    //     Ok(*reconstructed)
    // }
}

impl<'a, T: Serialize + Deserialize<'a>> Deserialize<'a> for MySender<T> {
    fn deserialize<D>(d: D) -> Result<MySender<T>, D::Error>
    where
        D: Deserializer<'a>,
    {
        d.deserialize_newtype_struct(
            "MySender",
            MySenderVisitor {
                marker: PhantomData,
            },
        )
    }
}

#[cfg(test)]
mod single_process_channel_tests {
    use std::sync::Arc;

    use crate::MySender;

    // This test works / does not show signs of UB
    #[test]
    fn serialize_roundtrip_bincode2() {
        let generic_sender = MySender {
            inner: Arc::new(42),
        };
        let config = bincode2::config::legacy();
        let data = bincode2::serde::encode_to_vec(&generic_sender, config.clone()).unwrap();
        eprintln!("Serialized: {data:?} - len: {}", data.len());

        let (reconstructed, _len): (MySender<u64>, _) =
            bincode2::serde::decode_from_slice(&data, config).unwrap();
        reconstructed.send(42).unwrap();
    }

    // This test case manifests UB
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
}
