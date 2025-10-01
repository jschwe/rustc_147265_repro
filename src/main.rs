use std::hint::black_box;
use serde::{Deserialize, Serialize};
use crossbeam_channel::Sender;
use ipc_channel::ipc::IpcSender;


#[derive(Deserialize, Serialize)]
struct GenericSender<T: Serialize>(GenericSenderVariants<T>);

#[derive(Serialize, Deserialize)]
enum GenericSenderVariants<T>
where T: Serialize
{
    Ipc(ipc_channel::ipc::IpcSender<T>),
    #[serde(with = "custom_serde")]
    Crossbeam(crossbeam_channel::Sender<Result<T, ipc_channel::Error>>),
}

impl<T> GenericSender<T>
where
    T: Serialize
{
    pub fn send(&self, data: T) -> Result<(), ()> {
        match &self.0 {
            GenericSenderVariants::Ipc(sender) => { sender.send(data).map_err(|_| ()) },
            GenericSenderVariants::Crossbeam(sender) => { sender.send(Ok(data)).map_err(|_| ()) }
        }
    }
}

mod custom_serde {
    use std::{ptr};
    use std::hint::black_box;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use serde::de::{Error, Unexpected};

    type CrossbeamResultSender<T> = crossbeam_channel::Sender<Result<T, ipc_channel::Error>>;

    #[derive(Serialize, Deserialize)]
    struct SerializablePointer(usize);

    pub fn serialize<S, T>(sender: &CrossbeamResultSender<T>, s: S)
                           -> Result<S::Ok, S::Error>
    where S: Serializer, T: Serialize
    {
        let leaked_sender = Box::into_raw(Box::new(sender.clone()));
        let sender_clone_addr: usize = leaked_sender.expose_provenance();
        let serializable_sender = SerializablePointer(sender_clone_addr);
        s.serialize_newtype_struct("CrossbeamResultSender", &serializable_sender)
    }

    pub fn deserialize<'de, D, T>(d: D) -> Result<CrossbeamResultSender<T>, D::Error>
    where D: Deserializer<'de>,
          T: Serialize + Deserialize<'de>
    {
        let addr = SerializablePointer::deserialize(d)?;
        let addr = addr.0;
        if addr == 0 {
            return Err(D::Error::invalid_value(Unexpected::Unsigned(addr as u64), &"Null pointer"));
        }
        else if addr % align_of::<T>() != 0 {
            return Err(D::Error::invalid_value(Unexpected::Unsigned(addr as u64), &"addr was not aligned correctly to the expected type"));
        }
        let ptr: *mut CrossbeamResultSender<T> = ptr::with_exposed_provenance_mut(addr);
        // SAFETY: We know we are in the same address space as the sender, so we can safely
        // reconstruct the Box.
        #[allow(unsafe_code)]
        let sender = unsafe { Box::from_raw(ptr) };
        Ok(*sender)
    }
}

// -----------------------
// Maybe useless stuff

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

impl<T: Serialize> core::fmt::Debug for GenericSender<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter) -> core::fmt::Result {
        write!(f, "Sender(..)")
    }
}

// -----------------------

#[cfg(test)]
mod test {
    use std::hint::black_box;
    use bincode::Options;
    use crossbeam_channel::Sender;
    use ipc_channel::ipc::IpcSender;
    use crate::{GenericSender, GenericSenderVariants};

    #[test]
    fn serialize_roundtrip_bincode() {
        let (sender, receiver): (Sender<Result<u64, ipc_channel::Error>>, _) = crossbeam_channel::unbounded();
        let sender = GenericSender(black_box(GenericSenderVariants::Crossbeam(sender)));
        let mut data = Vec::with_capacity(1024);
        let msg = (sender, black_box(10_u64), black_box(1012122_u64));
        let msg = black_box(msg);
        bincode::serialize_into(&mut data, &msg).expect("Serialization failed");
        let (reconstructed, num1, num2): (GenericSender<u64>, u64, u64) =
            bincode::deserialize(&data).expect("Deserialization failed");
        black_box(&reconstructed);
        black_box(&num1);
        black_box(&num2);
        assert_eq!(num1, 10);
        reconstructed.send(black_box(42)).unwrap();
        let num = receiver.recv().unwrap().unwrap();
        assert_eq!(num, black_box(42));
    }

    #[test]
    fn serialize_roundtrip_bincode_variant() {
        let (sender, receiver): (Sender<Result<u64, ipc_channel::Error>>, _) = crossbeam_channel::unbounded();
        let sender = GenericSender(black_box(GenericSenderVariants::Crossbeam(sender)));
        let mut data = Vec::with_capacity(1024);
        let msg = (sender, black_box(10_u64), black_box(1012122_u64));
        let msg = black_box(msg);
        let opts = bincode::options().with_varint_encoding().reject_trailing_bytes();
        opts.serialize_into(&mut data, &msg).expect("Serialization failed");
        let (reconstructed, num1, num2): (GenericSender<u64>, u64, u64) =
            opts.deserialize(&data).expect("Deserialization failed");
        black_box(&reconstructed);
        black_box(&num1);
        black_box(&num2);
        assert_eq!(num1, 10);
        reconstructed.send(black_box(42)).unwrap();
        let num = receiver.recv().unwrap().unwrap();
        assert_eq!(num, black_box(42));
    }

    #[test]
    fn serialize_roundtrip() {
        let (sender, receiver): (Sender<Result<u64, ipc_channel::Error>>, _) = crossbeam_channel::unbounded();
        let sender = GenericSender(GenericSenderVariants::Crossbeam(sender));
        let (ipc_sender, ipc_receiver): (IpcSender<GenericSender<u64>>, _) = ipc_channel::ipc::channel().unwrap();
        ipc_sender.send(sender).unwrap();
        let sender = ipc_receiver.recv().unwrap();
        sender.send(black_box(42)).unwrap();
        let num = receiver.recv().unwrap().unwrap();
        assert_eq!(num, black_box(42));
    }

}

fn main() {
    let (sender, receiver): (Sender<Result<u64, ipc_channel::Error>>, _) = crossbeam_channel::unbounded();
    let sender = GenericSender(GenericSenderVariants::Crossbeam(sender));
    let (ipc_sender, ipc_receiver): (IpcSender<GenericSender<u64>>, _) = ipc_channel::ipc::channel().unwrap();
    ipc_sender.send(sender).unwrap();
    let sender = ipc_receiver.recv().unwrap();
    sender.send(black_box(42)).unwrap();
    let num = receiver.recv().unwrap().unwrap();
    assert_eq!(num, black_box(42));
    println!("Done!");
}