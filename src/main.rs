/* This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at https://mozilla.org/MPL/2.0/. */

fn main() {
    // let (sender, receiver): (Sender<Result<u64, ipc_channel::Error>>, _) = crossbeam_channel::unbounded();
    // let sender = GenericSender(GenericSenderVariants::Crossbeam(sender));
    // let (ipc_sender, ipc_receiver): (IpcSender<GenericSender<u64>>, _) = ipc_channel::ipc::channel().unwrap();
    // ipc_sender.send(sender).unwrap();
    // let sender = ipc_receiver.recv().unwrap();
    // sender.send(black_box(42)).unwrap();
    // let num = receiver.recv().unwrap().unwrap();
    // assert_eq!(num, black_box(42));
    // println!("Done!");
}
